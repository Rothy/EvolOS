//! Puts the list, the lines to devices and those to other managers together:
//! one side is the chat, the other one the network.

use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::{PublicKey, Request};
use evolos_protocol::{
    ConnectionEvent, ControlEvent, ControlRequest, DeskState, DeviceConnectionRequest,
    DeviceListRequest, DeviceProblem, DeviceWifiEvent, DeviceWifiRequest, DevicesEvent,
    DevicesRequest, FIRST_ACCEPTED, PairingProblem, RemoteAnswer, RemoteSide, Saving, SessionEvent,
    UnitConnectionEvent, UnitConnectionRequest, VISITS_PER_MESSAGE,
};
use evolos_secure::{Identity, Random};
use evolos_unit::{
    Act, Answer, Call, MOST_MESSAGE, Managers, News, Order, Part, PartName, Unit, Unreadable,
};
use serde::Serialize;

use crate::{
    arrivals::Agreed,
    automation::{Automation, Results},
    desk::{self, Desk, FromDesk, ToDesk, Way, id_of_request, is_of_another, refused, way},
    devices::{Devices, Input, NotAdded, Output, Watcher, forget},
    front::{self, Front, PairedHere},
    lines::{Lines, Step},
    pairing::{Paired, wipe},
    remote::{self, ForRemote, Here, Rules, There, Wish},
    stick::OnStick,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Chat(DevicesEvent),
    Network(DeviceConnectionRequest),
    Units(UnitConnectionRequest),
    Keys(DeviceWifiRequest),
    /// For the log.
    Note(&'static str),
    /// For the log as well.
    Log(String),
    /// Restarts this computer, because its chat does not do it.
    Restart,
}

/// Where a paired device got its place in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Added {
    /// Here, under this key.
    Here(Vec<Effect>, PublicKey),
    /// Another computer keeps the list. Its answer comes with [`Center::next_shown`].
    Later,
}

pub struct Center {
    pub devices: Devices,
    pub on_stick: OnStick,
    lines: Lines,
    managers: Managers<Devices>,
    automation: Automation,
    /// For the people at other managers, while this one keeps the list.
    pub(crate) desk: Desk,
    /// For the person here, while another one does.
    pub(crate) front: Front,
    /// What managers want at this computer.
    here: Here,
    /// What a person here wants from other computers.
    there: There,
    /// What a session needs next.
    for_remote: VecDeque<ForRemote>,
    /// What a change of its place led to, until the next [`Center::go_on`].
    waiting: Vec<Effect>,
    /// Other managers may need a newer list.
    pub(crate) may_share: bool,
    /// As it was when somebody looked last.
    unit: Option<Unit>,
    random: Random,
    me: Option<Identity>,
    has_network: bool,
    /// How often the cell `keys` was asked. A pairing and a move share its channel, so they
    /// share the numbers.
    questions: u32,
    /// Carries the messages between two EvolOS in place of the library.
    #[cfg(test)]
    pub(crate) fake: Option<crate::apart_tests::FakeLine>,
    /// The same for the desk.
    #[cfg(test)]
    pub(crate) fake_desk: Option<crate::desk_tests::FakeLines>,
    /// Hears the direct calls in place of the library.
    #[cfg(test)]
    pub(crate) fake_calls: Option<crate::remote_tests::FakeCalls>,
}

impl Center {
    pub fn new(random: Random) -> Self {
        Center {
            devices: Devices::default(),
            on_stick: OnStick::default(),
            lines: Lines::new(random),
            managers: Managers::new(random),
            automation: Automation::new(),
            desk: Desk::default(),
            front: Front::default(),
            here: Here::new(random),
            there: There::new(random),
            for_remote: VecDeque::new(),
            waiting: Vec::new(),
            may_share: true,
            unit: None,
            random,
            me: None,
            has_network: false,
            questions: 0,
            #[cfg(test)]
            fake: None,
            #[cfg(test)]
            fake_desk: None,
            #[cfg(test)]
            fake_calls: None,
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
            self.automation.list_read();
            self.on_stick.set_unit(self.devices.unit().map(id));
            self.look();
        }
        Ok(is_new)
    }

    /// Takes a part of what the stick has for Automation. After an error, it stays
    /// on the stick as it is, and everything else works.
    pub fn automation_loaded(&mut self, data: &[u8], last: bool) -> Result<bool, Unreadable> {
        let had_one = self.devices.seat().follower().is_some();
        let result = self
            .on_stick
            .receive_automation(data, last, &mut self.devices);
        match result {
            Ok(true) if !had_one => {
                let results = self.automation.record_came(&mut self.devices);
                let effects = self.finish(results);
                self.waiting.extend(effects);
            }
            Ok(false) => {}
            _ => {
                self.automation.record_read();
                self.look();
            }
        }
        result
    }

    /// What became of the last state of Automation for the stick.
    pub fn automation_saved(&mut self, saving: Saving) {
        self.on_stick.automation_saved(saving, &mut self.devices);
        if saving == Saving::Fails {
            // It can still come later, but nobody knows whether it does.
            self.automation.record_read();
            self.look();
        }
    }

    /// The stick has what the storage was asked for with this number.
    pub fn automation_confirmed(&mut self, number: u32) {
        self.on_stick.automation_confirmed(number);
    }

    /// Whether the stick here lacks something that it may still get.
    fn look_at_stick(&mut self) {
        let seat = self.devices.seat();
        let has = self.on_stick.has();
        self.managers.is_saving =
            seat.follower().is_some() && has.is_ok_and(|has| has < Some(seat.changes()));
    }

    /// Takes a part of what this computer keeps about its unit for itself. After an
    /// error, it stays on the stick as it is.
    pub fn unit_loaded(&mut self, data: &[u8], last: bool) -> Result<bool, Unreadable> {
        self.on_stick.receive_unit(data, last)
    }

    /// What became of the last state of it for the stick.
    pub fn unit_saved(&mut self, saving: Saving) {
        self.on_stick.unit_saved(saving);
    }

    /// The version of this EvolOS.
    pub fn set_version(&mut self, version: String) {
        self.here.set_version(version);
    }

    /// The clock of all cells began then, in milliseconds since 1970.
    pub fn set_time(&mut self, started: u64) {
        self.here.shown.set_time(started);
    }

    /// The next thing that a session needs from the manager of the cells or from a small
    /// cell. Ask until nothing comes, after everything else here.
    pub fn next_remote(&mut self) -> Option<ForRemote> {
        self.for_remote.pop_front()
    }

    /// A new channel to a small cell. It waits for the next session of its side, in place
    /// of one that waits already.
    pub fn session_connected(&mut self, side: RemoteSide, now: Duration) -> Vec<Effect> {
        let steps = match side {
            RemoteSide::Shown => self.here.shown.connected(),
            RemoteSide::Looker => self.there.looker.connected(),
        };
        self.carry_out(steps, now)
    }

    /// The channel that waited is gone.
    pub fn session_left(&mut self, side: RemoteSide) {
        if side == RemoteSide::Looker {
            self.there.looker.left();
        }
    }

    /// From the small cell of the session that goes on.
    pub fn session(&mut self, side: RemoteSide, event: SessionEvent, now: Duration) -> Vec<Effect> {
        let steps = match side {
            RemoteSide::Shown => self.here.shown.event(event, now),
            RemoteSide::Looker => self.there.looker.event(event, now),
        };
        self.carry_out(steps, now)
    }

    /// The channel of the session that goes on is gone. If the manager of the cells still
    /// has something to say, hear that first.
    pub fn session_lost(&mut self, side: RemoteSide, now: Duration) -> Vec<Effect> {
        let steps = match side {
            RemoteSide::Shown => self.here.shown.lost(now),
            RemoteSide::Looker => self.there.looker.lost(),
        };
        self.carry_out(steps, now)
    }

    /// `FromManager::RemoteStopped`: a person here does not show this screen any more.
    pub fn remote_stopped(&mut self, now: Duration) -> Vec<Effect> {
        let steps = self.here.shown.stopped(now);
        self.carry_out(steps, now)
    }

    /// Looks where Automation runs now.
    pub(crate) fn look(&mut self) {
        let results = self.automation.look(&mut self.devices);
        let effects = self.finish(results);
        self.waiting.extend(effects);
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
        let changes = self.devices.seat().changes();
        let newest = self.managers.waits_for_stick().then_some(changes);
        self.on_stick.waits_for = self.automation.waits_for().max(newest);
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
            // It obeys the unit already, but nobody takes it into the list now.
            return Err(PairingProblem::Away);
        }
        let result = self.devices.paired(paired.key, name, &paired.addresses);
        let outputs = result.map_err(|problem| match problem {
            NotAdded::Full => PairingProblem::Full,
            NotAdded::Name | NotAdded::Known => PairingProblem::Name,
        })?;
        self.changed();
        Ok(self.told(outputs))
    }

    /// Takes over what a pairing led to. A device that only got its Wi-Fi keeps
    /// everything that the list has about it. `id` is the one of the request.
    pub fn agreed(
        &mut self,
        id: u32,
        agreed: &Agreed,
        paired: &Paired,
        now: Duration,
    ) -> Result<Added, PairingProblem> {
        let device = paired.key;
        let new = agreed.name.as_ref().map(|name| PairedHere {
            id: Some(id),
            device,
            name: name.clone(),
            is_typed: agreed.is_typed,
            at: paired.addresses.clone(),
            functions: agreed.functions.clone(),
        });
        match new {
            Some(new) if self.devices.is_passive() => {
                self.front.paired(new, now);
                Ok(Added::Later)
            }
            Some(new) => Ok(Added::Here(self.take_in(new)?, device)),
            None => {
                self.at_cable(device);
                Ok(Added::Here(Vec::new(), device))
            }
        }
    }

    /// The device obeys the unit already, so a name that another one has does not stop it.
    fn take_in(&mut self, new: PairedHere) -> Result<Vec<Effect>, PairingProblem> {
        let name = &self.devices.name_for(new.device, &new.name, new.is_typed);
        let paired = Paired {
            key: new.device,
            addresses: new.at,
        };
        let effects = self.paired(name, &paired)?;
        self.devices.expect(new.device, new.functions);
        self.devices.decide_wifi(new.device);
        Ok(effects)
    }

    /// The same for a device that another manager paired. `from`: which one. `None` if it was
    /// paired here while another computer kept the list. Then it is only added if this one is
    /// the active manager of a unit by now. Otherwise the answer is
    /// [`PairingProblem::Away`]: the device obeys a unit that this computer has left. The
    /// chat here hears an answer only with a [`PairedHere::id`].
    pub(crate) fn add(&mut self, from: Option<PublicKey>, new: PairedHere) -> Vec<Effect> {
        let (id, device) = (new.id, new.device);
        let is_ours = self.devices.unit().is_some() && !self.devices.is_fixed();
        let result = if from.is_some() || is_ours {
            self.take_in(new)
        } else {
            Err(PairingProblem::Away)
        };
        let (mut effects, problem) = match result {
            Ok(effects) => (effects, None),
            Err(problem) => (Vec::new(), Some(problem)),
        };
        let answer = id.map(|id| match problem {
            Some(problem) => DevicesEvent::NotPaired { id, problem },
            None => DevicesEvent::Paired { id, device },
        });
        match (from, answer) {
            (Some(from), Some(answer)) => self.desk.added(from, device, answer),
            (None, Some(answer)) => effects.push(Effect::Chat(answer)),
            _ => {}
        }
        effects
    }

    /// The device with this key says something over the cable, or somebody says so in its
    /// name. What a person does there goes before a move.
    pub fn at_cable(&mut self, key: PublicKey) {
        if self.devices.is_passive() {
            self.front.at_cable(key);
        } else {
            self.devices.decide_wifi(key);
        }
    }

    /// The number for a new question to the cell `keys`.
    pub fn next_question(&mut self) -> u32 {
        self.questions = self.questions.wrapping_add(1);
        self.questions
    }

    /// An answer of the cell `keys` that is not for a pairing.
    pub fn keys(&mut self, event: DeviceWifiEvent, now: Duration) -> Vec<Effect> {
        let outputs = self.devices.keys_answered(event, now);
        self.follow_all(outputs, now)
    }

    pub fn keys_lost(&mut self) {
        self.devices.keys_lost();
    }

    /// Nothing is sent to a device by these.
    fn told(&mut self, outputs: Vec<Output>) -> Vec<Effect> {
        let mut effects = Vec::new();
        for output in outputs {
            match output {
                Output::Chat(event) => {
                    self.automation.heard(&event);
                    self.told_unit(&event);
                    self.desk.heard(&event);
                    let event = self.desk.take_answer(event);
                    let event = event.filter(|event| self.is_page_here(event));
                    if let Some(event) = event.filter(|event| self.front.lets_through(event)) {
                        self.front.told(&event);
                        effects.push(Effect::Chat(event));
                    }
                }
                Output::Control { number, result } => self.automation.answered(number, result),
                Output::Measured(device) => self.automation.measured(device),
                Output::Keys(request) => effects.push(Effect::Keys(request)),
                Output::Send { .. }
                | Output::Disconnect(_)
                | Output::HangUp(_)
                | Output::Leave { .. }
                | Output::LeaveLater { .. } => {}
            }
        }
        effects
    }

    /// Whether the chat here has this page open. A device also says what it measures if only
    /// another manager looks at it.
    fn is_page_here(&self, event: &DevicesEvent) -> bool {
        match event {
            DevicesEvent::Details { device, .. }
            | DevicesEvent::Part { device, .. }
            | DevicesEvent::Picture { device, .. } => {
                self.devices.is_watched_by(Watcher::Here, *device)
            }
            _ => true,
        }
    }

    /// Hands on what came out of Automation, if none of it is for a device.
    fn finish(&mut self, results: Results) -> Vec<Effect> {
        let mut effects = self.told(results.outputs);
        effects.extend(results.notes.into_iter().map(Effect::Note));
        for (to, message) in results.messages {
            effects.extend(self.say(to, &message));
        }
        effects
    }

    /// The line to Automation on another EvolOS, see [`Managers::way`].
    fn way(&self, to: PublicKey) -> Option<u32> {
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            return fake.way(to);
        }
        self.managers.way(PartName::Automation, to, &self.devices)
    }

    /// To Automation on another EvolOS.
    pub(crate) fn say(&mut self, to: PublicKey, message: &[u8]) -> Vec<Effect> {
        #[cfg(test)]
        if let Some(fake) = &mut self.fake {
            fake.said.push((to, message.into()));
            return Vec::new();
        }
        self.send(PartName::Automation, to, message)
    }

    fn send(&mut self, name: PartName, to: PublicKey, message: &[u8]) -> Vec<Effect> {
        let acts = self.managers.send_message(name, to, message, &self.devices);
        // A message is on its way or not, and leads to nothing else here.
        let effects = acts.into_iter().filter_map(|act| match act {
            Act::Network(request) => Some(Effect::Units(request)),
            _ => None,
        });
        effects.collect()
    }

    /// To the desk or the front of another EvolOS.
    fn say_desk(&mut self, to: PublicKey, message: &impl Serialize) -> Vec<Effect> {
        let message = postcard::to_allocvec(message).expect("a message can always be written");
        if message.len() > MOST_MESSAGE {
            // It would disappear without a word.
            return Vec::from([Effect::Note("a message for another manager is too long")]);
        }
        #[cfg(test)]
        if let Some(fake) = &mut self.fake_desk {
            fake.said.push((to, message));
            return Vec::new();
        }
        self.send(PartName::Desk, to, &message)
    }

    /// Something from the desk or the front of another EvolOS. The number of the line says
    /// who kept the list when it was read. That can be somebody else by now.
    pub(crate) fn hear_desk(
        &mut self,
        from: PublicKey,
        line: u32,
        data: &[u8],
        now: Duration,
    ) -> Vec<Effect> {
        if line < FIRST_ACCEPTED {
            match FromDesk::read(data) {
                Some(message) => self.front.receive(message, from, line, now),
                None => self.front.unreadable(from, line),
            }
            return Vec::new();
        }
        let Some(message) = ToDesk::read(data) else {
            self.desk.unreadable(from, line);
            return Vec::new();
        };
        let steps = self.desk.receive(message, from, line, &self.devices);
        self.do_for_desk(steps, now)
    }

    fn do_for_desk(&mut self, steps: Vec<desk::Step>, now: Duration) -> Vec<Effect> {
        let mut effects = Vec::new();
        for step in steps {
            effects.extend(match step {
                desk::Step::Say(to, message) => self.say_desk(to, &message),
                desk::Step::Ask(request) => self.asked(request, now),
                desk::Step::Watch(who, device) => {
                    let outputs = self.devices.watch(Watcher::Manager(who), device, now);
                    self.follow_all(outputs, now)
                }
                desk::Step::AtCable(device) => {
                    self.devices.decide_wifi(device);
                    Vec::new()
                }
                desk::Step::Add(from, new) => self.add(Some(from), new),
                desk::Step::Note(note) => Vec::from([Effect::Note(note)]),
            });
        }
        effects
    }

    /// Goes on with the managers that show the list of this one, or with the one whose list
    /// this one shows.
    pub(crate) fn go_on_desk(&mut self, now: Duration) -> Vec<Effect> {
        let way = |to| self.managers.way(PartName::Desk, to, &self.devices);
        let unit = self.devices.unit();
        let active = unit.map(|unit| unit.role.active);
        let there = active.filter(|_| self.devices.is_passive());
        let there = there.map(|key| front::There {
            key,
            line: way(key),
        });
        let others = unit.filter(|_| there.is_none());
        let others = others.into_iter().flat_map(|unit| &unit.members.all);
        let ways: Vec<(PublicKey, u32)> = others
            .filter_map(|one| Some((one.key, way(one.key)?)))
            .collect();
        #[cfg(test)]
        let ways = match &self.fake_desk {
            Some(fake) => fake.ways.clone(),
            None => ways,
        };
        let steps = self.desk.go_on(&ways, &self.devices, now);
        let mut effects = self.do_for_desk(steps, now);
        let turn = self.front.go_on(there, now);
        if let Some(there) = there {
            for message in &turn.messages {
                effects.extend(self.say_desk(there.key, message));
            }
        }
        effects.extend(turn.note.map(Effect::Note));
        effects.extend(turn.chat.into_iter().map(Effect::Chat));
        if turn.shows_copy {
            effects.extend(self.follow(Vec::from([Step::Device(Input::ChatConnected)]), now));
        }
        for new in turn.add_here {
            effects.extend(self.add(None, new));
        }
        effects
    }

    /// Whether this computer has something to say to another one about the devices.
    #[cfg(test)]
    pub(crate) fn is_desk_due(&self, now: Duration) -> bool {
        let due = [self.desk.deadline(), self.front.deadline()];
        due.into_iter().flatten().any(|due| due <= now)
    }

    /// The next event for the chat from the manager that keeps the list. Ask only while
    /// nothing else waits for the chat and it reads.
    pub fn next_shown(&mut self) -> Option<DevicesEvent> {
        self.front.next()
    }

    /// Which computer changes the devices for the person here.
    pub fn desk_state(&self) -> DeskState {
        self.front.state()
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
        let mut effects = self.act(acts, now);
        self.lose_views(now);
        self.here.chat_connected(now);
        self.front.chat_connected();
        effects.extend(self.show_all(now));
        effects
    }

    /// The rest follows with the next [`Center::go_on`].
    pub fn chat_lost(&mut self, now: Duration) {
        self.lose_views(now);
        self.here.chat_lost(now);
        self.front.chat_lost();
        self.desk.chat_lost();
        self.devices.chat_lost();
    }

    fn lose_views(&mut self, now: Duration) {
        self.there.watch(None, now);
        let steps = self.there.looker.chat_lost(now);
        let effects = self.carry_out(steps, now);
        self.waiting.extend(effects);
    }

    /// Everything that the chat has to know. The choice for the managers follows with
    /// the next [`Center::go_on`].
    pub fn show_all(&mut self, now: Duration) -> Vec<Effect> {
        self.here.tell_choice();
        let mut effects = self.follow(Vec::from([Step::Device(Input::ChatConnected)]), now);
        let state = self.front.state();
        let is_unit = |effect: &Effect| matches!(effect, Effect::Chat(DevicesEvent::Unit(_)));
        // A chat that hears nothing about it knows that it is here.
        if state != DeskState::Here
            && let Some(at) = effects.iter().position(is_unit)
        {
            effects.insert(at + 1, Effect::Chat(DevicesEvent::Desk(state)));
        }
        // It needs the device in its list to show what this is about.
        let question = self.automation.question();
        let question = question.map(|question| DevicesEvent::Question(Some(question)));
        effects.extend(question.map(Effect::Chat));
        let open = self.here.show_all(now);
        effects.extend(self.carry_out(open, now));
        effects
    }

    pub fn control_connected(&mut self) -> Vec<Effect> {
        let outputs = self.automation.connected(&mut self.devices);
        self.told(outputs)
    }

    pub fn control_lost(&mut self) -> Vec<Effect> {
        let outputs = self.automation.lost(&mut self.devices);
        self.told(outputs)
    }

    /// Whether Automation may ask for more.
    pub fn hears_control(&self) -> bool {
        self.automation.hears()
    }

    /// Whether Automation here uses the devices of another EvolOS.
    pub fn is_through(&self) -> bool {
        self.automation.is_through()
    }

    /// The next message for Automation, while it reads.
    pub fn next_control(&mut self) -> Option<ControlEvent> {
        self.automation.next(&self.devices)
    }

    /// A wish of Automation, or what it has to remember. It changes nothing in the
    /// list.
    pub fn control(&mut self, request: ControlRequest, now: Duration) -> Vec<Effect> {
        self.look();
        let results = self.automation.ask(request, &mut self.devices, now);
        let mut effects = self.follow_results(results, now);
        effects.extend(self.settle(now));
        effects
    }

    fn settle(&mut self, now: Duration) -> Vec<Effect> {
        let outputs = self.automation.settle(&self.devices, now);
        self.told(outputs)
    }

    /// Something for Automation, from the EvolOS that has the other part.
    pub(crate) fn message(&mut self, from: PublicKey, data: &[u8], now: Duration) -> Vec<Effect> {
        self.look();
        let Some(line) = self.way(from) else {
            return Vec::new();
        };
        let devices = &mut self.devices;
        let outputs = self.automation.receive(from, data, line, devices, now);
        self.follow_all(outputs, now)
    }

    /// Goes on with the EvolOS that has the other part.
    fn go_on_apart(&mut self, now: Duration) -> Vec<Effect> {
        self.look();
        let mut effects = core::mem::take(&mut self.waiting);
        let partner = self.automation.partner();
        let line = partner.and_then(|partner| self.way(partner));
        let results = self.automation.go_on(line, &mut self.devices, now);
        effects.extend(self.finish(results));
        effects
    }

    pub fn units_connected(&mut self, now: Duration) -> Vec<Effect> {
        let acts = self.managers.network_connected(&mut self.devices, now);
        self.act(acts, now)
    }

    pub fn units_lost(&mut self, now: Duration) -> Vec<Effect> {
        let acts = self.managers.network_lost(&mut self.devices, now);
        self.act(acts, now)
    }

    pub fn units(&mut self, event: UnitConnectionEvent, now: Duration) -> Vec<Effect> {
        self.look_at_stick();
        let Some(me) = &self.me else {
            return Vec::new();
        };
        let acts = self.managers.event(event, &mut self.devices, me, now);
        self.act(acts, now)
    }

    /// Other managers and devices change the unit, and nothing else in the list. To
    /// compare all of it after each of their messages would cost too much.
    fn look_at_unit(&mut self) {
        let new = self.devices.unit();
        if new == self.unit.as_ref() {
            return;
        }
        self.on_stick.set_unit(new.map(id));
        self.unit = new.cloned();
        self.changed();
    }

    pub(crate) fn act(&mut self, acts: Vec<Act<Vec<Output>>>, now: Duration) -> Vec<Effect> {
        let mut effects = Vec::new();
        // These are encrypted already. An answer to a message that came with them is
        // encrypted only below, so it has to leave behind them, or its line ends.
        let is_network = |act: &Act<_>| matches!(act, Act::Network(_));
        let (network, others): (Vec<_>, Vec<_>) = acts.into_iter().partition(is_network);
        for act in network.into_iter().chain(others) {
            match act {
                Act::Network(request) => effects.push(Effect::Units(request)),
                Act::News(news) => {
                    let event = event(news);
                    self.told_unit(&event);
                    effects.push(Effect::Chat(event));
                }
                Act::Changed(outputs) => {
                    self.changed();
                    effects.extend(self.told(outputs));
                }
                Act::Message {
                    part,
                    from,
                    line,
                    data,
                } => match part {
                    PartName::Automation => effects.extend(self.message(from, &data, now)),
                    PartName::Desk => effects.extend(self.hear_desk(from, line, &data, now)),
                    // The library uses it by itself.
                    PartName::Computers => {}
                },
                Act::Asked { id, from, call } => {
                    self.look_at_unit();
                    let rules = rules(&self.on_stick, &self.devices, &self.managers, &self.there);
                    let steps = self.here.asked(id, from, call, &rules, now);
                    effects.extend(self.carry_out(steps, now));
                }
                Act::Gone { id } => {
                    let steps = self.here.gone(id);
                    effects.extend(self.carry_out(steps, now));
                }
                Act::Answered { id, answer, .. } => {
                    let steps = self.there.answered(id, answer, now);
                    effects.extend(self.carry_out(steps, now));
                }
                Act::Over { id, why } => {
                    let mut steps = self.here.shown.line_over(id, why.clone(), now);
                    steps.extend(self.there.looker.line_over(id, why, now));
                    effects.extend(self.carry_out(steps, now));
                }
            }
        }
        effects
    }

    pub fn chat(&mut self, mut request: DevicesRequest, now: Duration) -> Vec<Effect> {
        // These numbers belong to other managers, and so would the answer.
        if id_of_request(&mut request).is_some_and(|id| is_of_another(*id)) {
            forget(request);
            return Vec::new();
        }
        let mut effects = match request {
            DevicesRequest::Answer { number, agreed } => {
                let devices = &mut self.devices;
                let results = self.automation.answer(number, agreed, devices, now);
                self.follow_results(results, now)
            }
            DevicesRequest::StartAutomationOver => {
                self.look();
                self.automation.start_over(&mut self.devices);
                Vec::new()
            }
            DevicesRequest::AllowRemote(choice) => {
                self.look_at_unit();
                self.on_stick.choose(choice);
                self.here.tell_choice();
                self.go_on_remote(now)
            }
            DevicesRequest::MyState(state) => {
                self.here.set_state(state);
                self.go_on_remote(now)
            }
            DevicesRequest::WatchPc(key) => {
                self.there.watch(key, now);
                self.go_on_remote(now)
            }
            DevicesRequest::OrderPc { to, order } => {
                let call = remote::Step::Call(to, Call::Order(order));
                self.carry_out([call], now)
            }
            DevicesRequest::AnswerRemote { number, answer } => {
                self.answer_remote(number, answer, now)
            }
            DevicesRequest::OpenRemote {
                id,
                to,
                what,
                layout,
                instead,
            } => {
                let wish = Wish {
                    id,
                    to,
                    what,
                    layout,
                    instead,
                };
                let steps = self.there.looker.open(wish, now);
                self.carry_out(steps, now)
            }
            DevicesRequest::CloseRemote(side) => {
                let steps = match side {
                    RemoteSide::Shown => self.here.shown.stop(now),
                    RemoteSide::Looker => self.there.looker.close(now),
                };
                self.carry_out(steps, now)
            }
            DevicesRequest::ReadVisits => self.show_visits(),
            DevicesRequest::CloseFromAfar => {
                let steps = self.here.shown.close_from_afar(now);
                self.carry_out(steps, now)
            }
            request if way(&request) == Way::Desk => self.wanted(request, now),
            request => self.asked(request, now),
        };
        effects.extend(self.settle(now));
        effects
    }

    /// What the person here wants from the computer that keeps the list. The front hears of
    /// another one only with the next [`Center::go_on`], so it does not decide this.
    fn wanted(&mut self, mut request: DevicesRequest, now: Duration) -> Vec<Effect> {
        if self.devices.is_passive() {
            let answers = self.front.ask(request);
            return answers.into_iter().map(Effect::Chat).collect();
        }
        // It changes nothing, and nobody asks again if the list stays here after all.
        if let DevicesRequest::Watch(device) = request {
            let outputs = self.devices.watch(Watcher::Here, device, now);
            return self.follow_all(outputs, now);
        }
        let problem = match self.devices.is_fixed() {
            // The list is changing hands.
            true => Some(DeviceProblem::NotReached),
            false => self.desk.own_problem(&mut request, &self.devices),
        };
        if let Some(problem) = problem {
            let answer = refused(&request, problem);
            return answer.map(Effect::Chat).into_iter().collect();
        }
        self.desk.asked(None, &request, &self.devices);
        self.asked(request, now)
    }

    fn answer_remote(&mut self, number: u32, answer: RemoteAnswer, now: Duration) -> Vec<Effect> {
        self.look_at_unit();
        let rules = rules(&self.on_stick, &self.devices, &self.managers, &self.there);
        let steps = self.here.answered(number, answer, &rules, now);
        self.carry_out(steps, now)
    }

    fn show_visits(&self) -> Vec<Effect> {
        let all = self.on_stick.visits();
        let count = all.len().div_ceil(VISITS_PER_MESSAGE).max(1);
        let event = |at: usize| DevicesEvent::Visits {
            visits: all
                .chunks(VISITS_PER_MESSAGE)
                .nth(at)
                .unwrap_or_default()
                .into(),
            last: at + 1 == count,
        };
        (0..count).map(event).map(Effect::Chat).collect()
    }

    fn asked(&mut self, request: DevicesRequest, now: Duration) -> Vec<Effect> {
        self.changed();
        if let Some(order) = order(&request) {
            if let Order::Run(..) = order {
                let is_held = self.managers.may_be_replaced();
                self.automation.hurry(&mut self.devices, is_held, now);
            }
            let me = self.me.as_ref();
            let acts = self.managers.order(order, &mut self.devices, me, now);
            return self.act(acts, now);
        }
        match request {
            DevicesRequest::StartUnit(name) => {
                let mut id = [0; 16];
                let id = (self.random)(&mut id).then_some(id);
                let event = self.devices.start_unit(&name, id);
                self.told_unit(&event);
                Vec::from([Effect::Chat(event)])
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
        // None of this is in the list, so nobody else has to hear of it.
        let outputs = self.devices.go_on_moving(visits, &mut self.questions, now);
        effects.extend(self.follow_all(outputs, now));
        self.look_at_unit();
        if core::mem::take(&mut self.may_share) {
            let random = self.random;
            self.devices.count_changes(|| {
                let mut stamp = [0; 4];
                // Without it, only a power cut at a bad moment matters.
                random(&mut stamp);
                u32::from_be_bytes(stamp)
            });
            self.on_stick.changed();
            self.unit = self.devices.unit().cloned();
        }
        // The others get the newest state together with who runs Automation.
        self.look();
        let is_held = self.managers.may_be_replaced();
        self.automation.keep(&mut self.devices, is_held, now);
        let has = self.on_stick.has();
        self.devices.is_keeping = self.automation.hear_stick(has, now);
        self.look_at_stick();
        let acts = self.managers.go_on(&mut self.devices, now);
        // Somebody else can be the active manager now.
        self.look_at_unit();
        effects.extend(self.act(acts, now));
        effects.extend(self.settle(now));
        effects.extend(self.go_on_apart(now));
        effects.extend(self.go_on_desk(now));
        effects.extend(self.go_on_remote(now));
        effects
    }

    /// The chat has to hear then what a person chose for this unit.
    fn told_unit(&mut self, event: &DevicesEvent) {
        if let DevicesEvent::Unit(Some(_)) = event {
            self.here.tell_choice();
        }
    }

    fn go_on_remote(&mut self, now: Duration) -> Vec<Effect> {
        let rules = rules(&self.on_stick, &self.devices, &self.managers, &self.there);
        let mut steps = self.here.go_on(&rules, now);
        steps.extend(self.there.go_on(now));
        let choice = self.here.choice_news(&self.on_stick, &self.devices);
        steps.extend(choice.map(remote::Step::Chat));
        self.carry_out(steps, now)
    }

    fn carry_out(
        &mut self,
        steps: impl IntoIterator<Item = remote::Step>,
        now: Duration,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        for step in steps {
            match step {
                remote::Step::Answer(id, answer) => {
                    let acts = self.answer(id, &answer, now);
                    effects.extend(self.act(acts, now));
                }
                remote::Step::Call(to, call) => {
                    let (id, acts) = self.call(to, &call, now).unzip();
                    // The end can be here already.
                    let steps = self.there.called(to, &call, id);
                    effects.extend(self.carry_out(steps, now));
                    effects.extend(self.act(acts.unwrap_or_default(), now));
                }
                remote::Step::Chat(event) => effects.push(Effect::Chat(event)),
                remote::Step::Log(line) => effects.push(Effect::Log(line)),
                remote::Step::Restart => effects.push(Effect::Restart),
                remote::Step::Cells(what) => self.for_remote.push_back(what),
                remote::Step::EndCall { id, has_goodbye } => {
                    let acts = self.end_call(id, has_goodbye, now);
                    effects.extend(self.act(acts, now));
                }
                remote::Step::CloseLooker => {
                    let steps = self.there.looker.close(now);
                    effects.extend(self.carry_out(steps, now));
                }
                remote::Step::VisitBegins(visit) => self.on_stick.visit_began(visit),
                remote::Step::VisitEnds { seconds, end } => self.on_stick.visit_ended(seconds, end),
            }
        }
        effects
    }

    fn answer(&mut self, id: u32, answer: &Answer, now: Duration) -> Vec<Act<Vec<Output>>> {
        #[cfg(test)]
        if let Some(fake) = &mut self.fake_calls {
            fake.answers.push((id, answer.clone()));
            return Vec::new();
        }
        self.managers.answer(id, answer, now)
    }

    fn end_call(&mut self, id: u32, has_goodbye: bool, now: Duration) -> Vec<Act<Vec<Output>>> {
        #[cfg(test)]
        if let Some(fake) = &mut self.fake_calls {
            fake.ended.push((id, has_goodbye));
            return Vec::new();
        }
        self.managers.end_call(id, has_goodbye, now)
    }

    /// `None` if this is no other computer of the unit, or nobody knows where it is.
    fn call(&mut self, to: PublicKey, call: &Call, now: Duration) -> Option<Called> {
        let me = self.me.as_ref()?;
        let is_member = self.devices.unit()?.members.knows(to);
        if !is_member || to.0 == *me.public() {
            return None;
        }
        #[cfg(test)]
        if let Some(fake) = &mut self.fake_calls {
            return fake.call(to, call).map(|id| (id, Vec::new()));
        }
        self.managers.call(to, call, me, now).ok()
    }

    pub fn deadline(&self, now: Duration) -> Option<Duration> {
        let lines = self
            .visits()
            .then(|| self.lines.deadline(&self.devices, now))
            .flatten();
        let managers = self.managers.deadline(&self.devices, now);
        let automation = self.automation.deadline(self.managers.may_be_replaced());
        let remote = [self.here.deadline(), self.there.deadline()];
        let all = [self.devices.deadline(), lines, managers, automation];
        let desk = [self.desk.deadline(), self.front.deadline()];
        let all = all.into_iter().chain(remote).chain(desk);
        all.flatten().min()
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
            let outputs = self.devices.handle(input, now);
            if core::mem::take(&mut self.devices.has_news) {
                self.changed();
            }
            for output in outputs {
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

    fn follow_results(&mut self, mut results: Results, now: Duration) -> Vec<Effect> {
        let outputs = core::mem::take(&mut results.outputs);
        let mut effects = self.follow_all(outputs, now);
        effects.extend(self.finish(results));
        effects
    }

    fn carry(&mut self, output: Output, effects: &mut Vec<Effect>, now: Duration) -> Vec<Step> {
        match output {
            output @ (Output::Chat(_)
            | Output::Control { .. }
            | Output::Measured(_)
            | Output::Keys(_)) => {
                effects.extend(self.told(Vec::from([output])));
                Vec::new()
            }
            Output::Send {
                device,
                number,
                request,
            } => {
                let steps = self.lines.send(device, number, &request, now);
                if let Request::Join(access) = *request {
                    wipe(access);
                }
                steps
            }
            Output::HangUp(device) => self.lines.hang_up(device, now),
            Output::Disconnect(device) => self.lines.forget(device),
            Output::Leave { device, number } => self.lines.say_goodbye(device, number, now),
            Output::LeaveLater {
                device,
                name,
                addresses,
            } => {
                self.lines.visit_once_more(device, name, addresses, now);
                Vec::new()
            }
        }
    }
}

/// The number of a call, and what has to happen for it.
type Called = (u32, Vec<Act<Vec<Output>>>);

/// What counts for managers at this moment.
fn rules<'a>(
    on_stick: &OnStick,
    devices: &'a Devices,
    managers: &Managers<Devices>,
    there: &There,
) -> Rules<'a> {
    let is_next = managers.waits_for_stick();
    Rules::new(on_stick, devices, is_next, there.looker.looks_at())
}

fn id(unit: &Unit) -> [u8; 16] {
    unit.members.id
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
