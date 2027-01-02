//! All sensors, what a person said about them, and what the chat has to hear of
//! them. An answer of a person counts only once device management has saved it. That
//! also holds for what they say about groups, nets and plans, which wait in the same
//! queue.

mod planning;

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    vec::Vec,
};
use core::time::Duration;
use evolos_device::MAX_NAME;
use evolos_protocol::{
    AutomationEvent, DeviceSensor, Group, MAX_SENSORS, MAX_TAG, Member, Sensor, ThingId, Use,
    Watched,
};

use crate::{
    answers::{About, Answers, Said},
    chores::Finding,
    groups::{Groups, Numbered, Presence},
    kept::{of_owner, short},
    memory::{Purposes, Saved},
    nets::Nets,
    proof::Trial,
    purpose::{MINUTE, Purpose},
    watch::Watch,
};

/// More have no room in what device management saves.
pub const MOST_PURPOSES: usize = 200;
/// How often time alone can change something, such as a sensor that is silent.
const LOOK: Duration = Duration::from_secs(10);
/// A value that nobody watches is an old one after this time.
const OLD: Duration = Duration::from_secs(30 * 60);
/// If a device still sends sensors after this time and never named one, that one is
/// gone. In a large home, one round takes up to five minutes, and a line can break in
/// the middle of it.
const READ: Duration = Duration::from_secs(15 * MINUTE as u64);
/// It measures only how warm its own chip is.
const OWN_WARMTH: &str = "MPU6050";
/// Made to measure the air around it.
const BEST: &str = "HTS221";

struct One {
    /// `None` until device management named it since the last start.
    told: Option<DeviceSensor>,
    is_gone: bool,
    watch: Option<Watch>,
    trial: Option<Trial>,
    /// What the chat knows.
    shown: Option<Sensor>,
}

#[derive(Default)]
pub struct Watching {
    all: BTreeMap<ThingId, One>,
    pub(crate) groups: Groups,
    pub(crate) nets: Nets,
    answers: Answers,
    for_chat: VecDeque<AutomationEvent>,
    changed: BTreeSet<ThingId>,
    /// Not there any more, but the chat still knows them. It hears of them before it
    /// learns new ones, which can have the same name.
    gone: BTreeSet<ThingId>,
    look_at: Option<Duration>,
    /// How many sensors the log knows.
    counted: usize,
    /// How many sensors needed a person at the last look.
    need: usize,
    /// Devices with sensors that a person accepted, as named on this channel.
    owners: BTreeSet<[u8; 16]>,
    /// When each of them sent something first and last on this channel.
    read: BTreeMap<[u8; 16], (Duration, Duration)>,
    is_complete: bool,
    /// Device management itself cannot be reached.
    is_lost: bool,
}

impl One {
    fn new() -> One {
        One {
            told: None,
            is_gone: false,
            watch: None,
            trial: None,
            shown: None,
        }
    }

    fn is_back(&mut self, now: Duration) {
        if core::mem::take(&mut self.is_gone)
            && let Some(watch) = &mut self.watch
        {
            watch.renew(now);
        }
    }

    /// How well it fits to the question. `None` if it does not at all.
    fn rank(&self) -> Option<u8> {
        if self.watch.is_some() {
            return Some(0);
        }
        let told = self.told.as_ref().filter(|_| !self.is_gone)?;
        let is_temperature = told.what == "temperature" && told.unit == "°C";
        match told.part.as_str() {
            _ if !is_temperature => None,
            OWN_WARMTH => None,
            BEST => Some(1),
            _ => Some(2),
        }
    }

    fn unwatched(&self, now: Duration) -> Watched {
        let measured = self.told.as_ref().and_then(|told| told.measured);
        match measured {
            Some(since) if now.saturating_sub(since) >= OLD => Watched::Silent { since },
            _ => Watched::Well,
        }
    }

    fn sensor(&mut self, id: &ThingId, is_asked: bool, now: Duration) -> Sensor {
        let watched = match &mut self.watch {
            Some(_) if self.is_gone => Watched::Gone,
            Some(watch) => watch.state(now),
            None => self.unwatched(now),
        };
        let purpose = self.watch.as_ref().map(Watch::purpose);
        let told = self.told.as_ref();
        let from = told.map(|told| &told.device);
        let from = from.or(purpose.map(|purpose| &purpose.from));
        Sensor {
            id: id.clone(),
            what: told.map_or_else(|| "temperature".into(), |told| told.what.clone()),
            unit: told.map_or_else(|| "°C".into(), |told| told.unit.clone()),
            thousandths: told.and_then(|told| told.thousandths),
            from: from.cloned().unwrap_or_default(),
            room: told.and_then(|told| told.room.clone()),
            is_asked,
            what_for: purpose.map(|purpose| purpose.what_for),
            limit: purpose.and_then(|purpose| purpose.limit),
            watched,
            proof: self.trial.as_mut().and_then(|trial| trial.shown(now)),
            is_quiet: purpose.is_some_and(|purpose| purpose.is_quiet),
        }
    }
}

/// What device management says.
impl Watching {
    /// Nothing is known to be new any more, but the values stay until then. Nobody
    /// answers on this channel any more.
    pub fn disconnected(&mut self, now: Duration) {
        self.away(now);
        self.answers.disconnected();
    }

    /// Everything comes again on the same channel. There, each state that was sent
    /// still gets its answer.
    pub fn away(&mut self, now: Duration) {
        // Perhaps it is saved. Then it comes back with the state.
        for asked in self.answers.away() {
            self.not_saved(asked);
        }
        self.owners.clear();
        self.read.clear();
        self.is_complete = false;
        self.is_lost = true;
        self.groups.lose_all(now);
        self.nets.devices.lose_all();
        self.reach(now);
        self.touch_all();
    }

    /// Every device with sensors was named. Its sensors come with the first visit,
    /// which can be much later.
    pub fn complete(&mut self, now: Duration) {
        self.is_complete = true;
        self.is_lost = false;
        self.reach(now);
        let lost = self
            .all
            .keys()
            .filter(|id| !self.owners.contains(&id.owner));
        let lost: Vec<ThingId> = lost.cloned().collect();
        lost.iter().for_each(|id| self.gone(id));
        self.groups.complete();
        self.nets.devices.complete();
    }

    /// A device has sensors, or none any more.
    pub fn bus(&mut self, owner: [u8; 16], is_accepted: bool, now: Duration) {
        self.groups.members_changed();
        self.groups.reach_changed = true;
        if !is_accepted {
            self.read.remove(&owner);
        }
        if is_accepted {
            if self.owners.len() < MAX_SENSORS {
                self.owners.insert(owner);
            }
            for id in self.of(owner) {
                if let Some(one) = self.all.get_mut(&id) {
                    one.is_back(now);
                }
                self.changed.insert(id);
            }
        } else if self.owners.remove(&owner) || self.is_complete {
            for id in self.of(owner) {
                self.gone(&id);
            }
        }
    }

    fn of(&self, owner: [u8; 16]) -> Vec<ThingId> {
        let own = of_owner(&self.all, owner);
        own.map(|(id, _)| id.clone()).collect()
    }

    /// Returns whether there is something new to save.
    pub fn learn(&mut self, told: DeviceSensor, now: Duration) -> bool {
        let id = told.id.clone();
        let is_known = self.all.contains_key(&id);
        if id.name.len() > MAX_NAME || (!is_known && self.all.len() >= MAX_SENSORS) {
            return false;
        }
        let told = DeviceSensor {
            part: short(told.part, MAX_NAME),
            what: short(told.what, MAX_NAME),
            unit: short(told.unit, MAX_NAME),
            device: short(told.device, MAX_NAME),
            room: told.room.map(|room| short(room, MAX_TAG)),
            ..told
        };
        self.groups.sensor(&id, true);
        if told.is_reached {
            self.read.entry(id.owner).or_insert((now, now)).1 = now;
        } else {
            // While it is away, it names nothing.
            self.read.remove(&id.owner);
        }
        let was_reached = self.all.get(&id).and_then(|one| one.told.as_ref());
        let was_reached = was_reached.map(|told| told.is_reached);
        self.groups.reach_changed |= was_reached != Some(told.is_reached);
        let one = self.all.entry(id.clone()).or_insert_with(One::new);
        one.is_back(now);
        let mut told = told;
        let mut is_news = false;
        if let Some(value) = told.thousandths {
            if let Some(watch) = &mut one.watch {
                let before = watch.purpose().has_settled;
                let counts = watch.learn(value, told.measured, now);
                is_news = watch.purpose().has_settled != before;
                // The card shows the value that is watched.
                if let Some(last) = one
                    .told
                    .as_ref()
                    .filter(|last| !counts && last.thousandths.is_some())
                {
                    (told.thousandths, told.measured) = (last.thousandths, last.measured);
                }
            }
            let last = one.told.as_ref().and_then(|last| last.measured);
            if let Some(trial) = &mut one.trial
                && (told.measured.is_none() || told.measured > last)
            {
                trial.learn(value, now);
            }
        }
        let is_first = one.told.is_none();
        let place = |told: &DeviceSensor| (told.device.clone(), told.room.clone());
        let is_same = one.told.as_ref().map(place) == Some(place(&told));
        self.nets.devices.is_unchecked |= !is_same;
        one.told = Some(told);
        self.reach(now);
        if is_first {
            self.touch(&id);
        } else {
            self.changed.insert(id);
        }
        is_news
    }

    /// Its device was removed. A purpose never goes silently with it.
    pub fn gone(&mut self, id: &ThingId) {
        self.groups.sensor(id, false);
        self.groups.reach_changed = true;
        self.nets.devices.is_unchecked = true;
        match self.all.get_mut(id) {
            Some(one) if one.watch.is_some() => {
                (one.is_gone, one.trial) = (true, None);
                self.touch(id);
            }
            _ => self.forget(id),
        }
    }

    /// Every sensor that is there, with its device and whether that is reached.
    fn reached(&self) -> impl Iterator<Item = ([u8; 16], bool)> {
        let there = self.all.iter().filter(|(_, one)| !one.is_gone);
        there.filter_map(|(id, one)| Some((id.owner, one.told.as_ref()?.is_reached)))
    }

    /// The same for groups, which also have to do with `things`.
    pub fn reach_groups(&mut self, things: impl Iterator<Item = ([u8; 16], bool)>, now: Duration) {
        let is_reached = !self.is_lost && is_any_reached(self.reached().chain(things));
        self.groups.reach(is_reached, now);
    }

    fn reach(&mut self, now: Duration) {
        let is_reached = !self.is_lost && is_any_reached(self.reached());
        for one in self.all.values_mut() {
            if let Some(watch) = &mut one.watch {
                watch.reach(is_reached, now);
            }
        }
    }

    fn forget(&mut self, id: &ThingId) {
        if let Some(one) = self.all.remove(id)
            && one.shown.is_some()
        {
            self.gone.insert(id.clone());
        }
        self.changed.remove(id);
        self.touch(id);
    }

    fn ids(&self, wanted: impl Fn(&One) -> bool) -> impl Iterator<Item = ThingId> {
        let all = self.all.iter().filter(move |(_, one)| wanted(one));
        all.map(|(id, _)| id.clone())
    }
}

/// What has to stay after a restart.
impl Watching {
    /// What counts now, without the answers that still wait.
    pub fn known(&self) -> Purposes {
        let all = self.all.values().filter_map(|one| one.watch.as_ref());
        let all = all.map(Watch::purpose);
        all.map(|one| (one.sensor.clone(), one.clone())).collect()
    }

    /// With every answer that is not saved yet, because it asks for that.
    pub fn purposes(&self) -> Purposes {
        self.all_said().purposes
    }

    /// The same for groups.
    pub fn all_groups(&self) -> Numbered {
        self.all_said().groups
    }

    /// The last state of [`Watching::all_said`] is on its way.
    pub fn sent(&mut self) {
        self.answers.sent();
    }

    /// Whether an answer still waits to be sent.
    pub fn is_waiting(&self) -> bool {
        self.answers.is_waiting()
    }

    /// What the oldest answer is about.
    pub fn about(&self) -> Option<About> {
        self.answers.first().map(Said::about)
    }

    /// Device management has saved the oldest state that was sent, or it could not.
    /// Returns how many answers changed something here, or could not.
    pub fn kept(&mut self, is_saved: bool, now: Duration) -> usize {
        let mut count = 0;
        for (asked, said) in self.answers.decided() {
            count += usize::from(said.is_some());
            match said.filter(|_| is_saved) {
                Some(Said::Sensor(sensor, purpose)) => self.set(sensor, purpose, now),
                Some(Said::Group { number, group, .. }) => self.groups.set(number, group),
                Some(Said::Net { number, net, .. }) => self.nets.set_net(number, net),
                Some(Said::Plan { number, plan, .. }) => self.nets.set_plan(number, plan),
                Some(Said::View { number, view, .. }) => self.nets.set_view(number, view),
                None => {}
            }
            self.for_chat.extend(asked.map(|id| match is_saved {
                true => AutomationEvent::Chosen { id },
                false => AutomationEvent::NotChosen { id },
            }));
        }
        if !is_saved {
            // What a person said after it can need it.
            self.check_waiting(&Saved::default());
        }
        count
    }

    /// Another EvolOS runs Automation now.
    pub fn end_role(&mut self) {
        let unsent = self.answers.end_role();
        unsent.iter().for_each(|asked| self.not_saved(*asked));
    }

    /// The stick may still get it. But then the next state takes it back, because
    /// the person heard that it does not count. Returns whether there is one.
    pub fn give_up(&mut self, now: Duration) -> bool {
        let late = self.answers.late(now);
        let asked = late.iter().flatten();
        asked.for_each(|asked| self.not_saved(*asked));
        if !late.is_empty() {
            self.check_waiting(&Saved::default());
        }
        !late.is_empty()
    }

    fn not_saved(&mut self, id: u32) {
        self.for_chat.push_back(AutomationEvent::NotChosen { id });
    }

    fn set(&mut self, id: ThingId, purpose: Option<Purpose>, now: Duration) {
        let Some(purpose) = purpose else {
            if let Some(one) = self.all.get_mut(&id) {
                (one.watch, one.trial) = (None, None);
                if one.is_gone || one.told.is_none() {
                    self.forget(&id);
                }
            }
            self.touch(&id);
            return;
        };
        let has_limit = purpose.limit.is_some();
        let one = self.all.entry(id.clone()).or_insert_with(One::new);
        let value = one
            .told
            .as_ref()
            .and_then(|told| Some((told.thousandths?, told.measured)));
        // The same answer again must not end an alert.
        let known = one
            .watch
            .take_if(|watch| is_same(watch.purpose(), &purpose));
        one.watch = Some(known.unwrap_or_else(|| {
            let mut watch = Watch::new(purpose, now);
            if let Some((value, measured)) = value {
                watch.learn(value, measured, now);
            }
            watch
        }));
        let value = value.filter(|_| has_limit);
        one.trial = value.map(|(value, _)| Trial::new(value, now));
        one.is_gone = self.is_complete && !self.owners.contains(&id.owner);
        self.reach(now);
        self.touch(&id);
    }

    /// These count from now on. Whatever is not among them has no purpose. Only
    /// that something was well once is never forgotten.
    pub fn remember(&mut self, mut new: Purposes, now: Duration) {
        let old: Vec<ThingId> = self.ids(|one| one.watch.is_some()).collect();
        for id in old {
            let known = self.all.get(&id).and_then(|one| one.watch.as_ref());
            let known = known.map(Watch::purpose);
            match new.remove(&id) {
                // Its watch goes on, or every break would begin its time again.
                Some(purpose) if known.is_some_and(|known| is_same(known, &purpose)) => {
                    if let Some(watch) = self.all.get_mut(&id).and_then(|one| one.watch.as_mut()) {
                        watch.settle(purpose.has_settled);
                        watch.set_quiet(purpose.is_quiet);
                    }
                    self.touch(&id);
                }
                other => self.set_quietly(id, other, now),
            }
        }
        for (id, purpose) in new {
            self.set_quietly(id, Some(purpose), now);
        }
    }

    /// Nobody just chose it, so nobody has to hold the sensor in the hand.
    fn set_quietly(&mut self, id: ThingId, purpose: Option<Purpose>, now: Duration) {
        self.set(id.clone(), purpose, now);
        if let Some(one) = self.all.get_mut(&id) {
            one.trial = None;
        }
    }
}

/// What the chat wants and hears.
impl Watching {
    /// False if it cannot be. Then the answer is on its way already.
    pub fn choose(&mut self, asked: u32, sensor: ThingId, what_for: Option<Use>) -> bool {
        let is_full = self.answers.is_full();
        let count = if is_full {
            MOST_PURPOSES
        } else {
            self.purposes().len()
        };
        let one = self.all.get(&sensor);
        let has_purpose = one.is_some_and(|one| one.watch.is_some());
        let is_there = one.is_some_and(|one| !one.is_gone && one.rank().is_some());
        let has_room = has_purpose || count < MOST_PURPOSES;
        let from = one.and_then(|one| {
            let told = one.told.as_ref().map(|told| &told.device);
            told.or_else(|| Some(&one.watch.as_ref()?.purpose().from))
        });
        let from = from.cloned();
        let is_possible = !is_full
            && match what_for {
                Some(_) => is_there && has_room && from.is_some(),
                None => has_purpose,
            };
        if !is_possible {
            self.not_saved(asked);
            return false;
        }
        let from = from.unwrap_or_default();
        let known = one.and_then(|one| Some(one.watch.as_ref()?.purpose().clone()));
        let purpose = what_for.map(|what_for| {
            let new = Purpose::new(sensor.clone(), from, what_for);
            known.filter(|known| is_same(known, &new)).unwrap_or(new)
        });
        self.add(asked, Said::Sensor(sensor, purpose))
    }

    /// The same for a group. `things` knows whether a member is among them. Sensors are
    /// here.
    pub fn save_group(
        &mut self,
        asked: u32,
        number: Option<u32>,
        group: Group,
        things: impl Fn(&Member) -> bool,
    ) -> bool {
        let is_there =
            |member: &Member| things(member) || is_there(&self.all, &self.owners, member);
        let good = if self.answers.is_full() {
            None
        } else {
            let all = self.all_groups();
            self.groups.check(number, group, all, is_there)
        };
        let Some((given, group)) = good else {
            self.not_saved(asked);
            return false;
        };
        let said = Said::Group {
            number: given,
            group: Some(group),
            is_new: number.is_none(),
        };
        self.add(asked, said)
    }

    pub fn remove_group(&mut self, asked: u32, number: u32) -> bool {
        let is_possible = !self.answers.is_full() && self.all_groups().contains_key(&number);
        if is_possible {
            let said = Said::Group {
                number,
                group: None,
                is_new: false,
            };
            self.answers.add(asked, said);
        } else {
            self.not_saved(asked);
        }
        is_possible
    }

    /// Looks which members of groups do not exist any more, if there may be others.
    pub fn check_members(&mut self, things: impl Fn(&Member) -> bool) {
        if self.groups.is_unchecked() {
            let is_unread = |member: &Member| match member {
                Member::Thing(id) => is_unread(&self.all, &self.owners, &self.read, id),
                Member::Device(_) => false,
            };
            let is_waiting = |member: &Member| {
                self.answers.all().any(|said| match said {
                    Said::Group { group, .. } => {
                        let mut groups = group.iter();
                        groups.any(|group| group.members.contains(member))
                    }
                    Said::Sensor(..) | Said::Net { .. } | Said::Plan { .. } | Said::View { .. } => {
                        false
                    }
                })
            };
            self.groups.check_members(is_waiting, |member| {
                if things(member) || is_there(&self.all, &self.owners, member) {
                    Presence::There
                } else if is_unread(member) {
                    Presence::Unclear
                } else {
                    Presence::Gone
                }
            });
        }
    }

    /// Whether a sensor still exists.
    pub fn presence(&self, id: &ThingId) -> Presence {
        if is_there(&self.all, &self.owners, &Member::Thing(id.clone())) {
            Presence::There
        } else if is_unread(&self.all, &self.owners, &self.read, id) {
            Presence::Unclear
        } else {
            Presence::Gone
        }
    }

    /// Whether its device is reached and its part answers.
    pub fn is_measured(&self, id: &ThingId) -> bool {
        let one = self.all.get(id).filter(|one| !one.is_gone);
        let told = one.and_then(|one| one.told.as_ref());
        !self.is_lost && told.is_some_and(|told| told.is_reached && told.thousandths.is_some())
    }

    /// What it measures now, in thousandths.
    pub fn value(&self, id: &ThingId) -> Option<i32> {
        let told = self.all.get(id)?.told.as_ref()?;
        told.thousandths.filter(|_| self.is_measured(id))
    }

    /// The device of each sensor, with its name and its room.
    pub fn places(&self) -> impl Iterator<Item = ([u8; 16], &str, Option<&str>)> {
        let there = self.all.iter().filter(|(_, one)| !one.is_gone);
        there.filter_map(|(id, one)| {
            let told = one.told.as_ref()?;
            Some((id.owner, told.device.as_str(), told.room.as_deref()))
        })
    }

    pub fn refuse(&mut self, asked: u32) {
        self.not_saved(asked);
    }

    pub fn prove(&mut self, sensor: &ThingId, now: Duration) {
        if let Some(one) = self.all.get_mut(sensor)
            && let Some(value) = one.told.as_ref().and_then(|told| told.thousandths)
            && one.watch.is_some()
        {
            one.trial = Some(Trial::new(value, now));
            self.touch(sensor);
        }
    }

    /// Returns whether there is something new to save.
    pub fn quiet(&mut self, sensor: &ThingId, is_quiet: bool) -> bool {
        let one = self.all.get_mut(sensor);
        let Some(watch) = one.and_then(|one| one.watch.as_mut()) else {
            return false;
        };
        watch.set_quiet(is_quiet);
        self.touch(sensor);
        true
    }

    pub fn chat_connected(&mut self) {
        self.for_chat.clear();
        self.gone.clear();
        self.groups.chat_connected();
        self.nets.chat_connected();
        for one in self.all.values_mut() {
            one.shown = None;
        }
        self.touch_all();
    }

    /// What was asked for is still saved, but nobody waits for the answer.
    pub fn chat_lost(&mut self) {
        self.for_chat.clear();
        self.answers.forget_chat();
        self.groups.chat_lost();
        self.nets.chat_lost();
    }

    /// How many there are, if that is another number than the last time.
    pub fn count(&mut self) -> Option<usize> {
        let count = self.all.len();
        (core::mem::replace(&mut self.counted, count) != count).then_some(count)
    }

    /// Time alone can have changed something. Returns how many sensors need a person,
    /// if these are others than the last time.
    pub fn look(&mut self, now: Duration) -> Option<usize> {
        if self.look_at.is_some_and(|at| now < at) {
            return None;
        }
        self.look_at = Some(now + LOOK);
        let mut need = 0;
        for (id, one) in &mut self.all {
            if let Some(watch) = &mut one.watch {
                need += usize::from(needs_a_person(watch, one.is_gone, now));
            }
            self.changed.insert(id.clone());
        }
        let is_new = need != core::mem::replace(&mut self.need, need);
        is_new.then_some(need)
    }

    /// What tasks are made of. A person can say that they want to hear nothing.
    pub fn findings(&mut self, now: Duration) -> impl Iterator<Item = Finding<'_>> {
        self.all.iter_mut().filter_map(move |(sensor, one)| {
            let watch = one.watch.as_mut()?;
            let watched = watch.state(now);
            let purpose = watch.purpose();
            (purpose.limit.is_some() && !purpose.is_quiet).then_some(Finding {
                sensor,
                what_for: purpose.what_for,
                from: &purpose.from,
                watched: if one.is_gone { Watched::Gone } else { watched },
            })
        })
    }

    pub fn next_for_chat(&mut self, now: Duration) -> Option<AutomationEvent> {
        if let Some(id) = self.gone.pop_first() {
            return Some(AutomationEvent::SensorGone(id));
        }
        // First what an answer is about, then the answer.
        while let Some(id) = self.changed.pop_first() {
            let is_asked = self.asked(id.owner) == Some(&id);
            let Some(one) = self.all.get_mut(&id) else {
                continue;
            };
            let sensor = one.sensor(&id, is_asked, now);
            if one.shown.as_ref() != Some(&sensor) {
                one.shown = Some(sensor.clone());
                return Some(AutomationEvent::Sensor(sensor));
            }
        }
        let group = self.groups.next_for_chat(now);
        let news = group.or_else(|| self.nets.next_for_chat());
        news.or_else(|| self.for_chat.pop_front())
    }

    /// When [`Watching::look`] or [`Watching::give_up`] has something to do.
    pub fn deadline(&self) -> Option<Duration> {
        let look_at = (!self.all.is_empty()).then(|| self.look_at.unwrap_or_default());
        look_at.into_iter().chain(self.answers.deadline()).min()
    }

    /// The one value of a device that a person is asked about.
    fn asked(&self, owner: [u8; 16]) -> Option<&ThingId> {
        let ranked = of_owner(&self.all, owner).filter_map(|(id, one)| Some((one.rank()?, id)));
        ranked.min().map(|(_, id)| id)
    }

    /// Another value of its device can be the one that is asked about now.
    fn touch(&mut self, id: &ThingId) {
        let own = of_owner(&self.all, id.owner);
        self.changed.extend(own.map(|(id, _)| id.clone()));
    }

    fn touch_all(&mut self) {
        self.changed = self.all.keys().cloned().collect();
    }
}

/// If not one of several devices is reached, it is not the fault of any of them. Each
/// device can come several times.
fn is_any_reached(devices: impl Iterator<Item = ([u8; 16], bool)>) -> bool {
    let mut owners = BTreeSet::new();
    let mut is_reached = false;
    for (owner, one) in devices {
        owners.insert(owner);
        is_reached |= one;
    }
    is_reached || owners.len() < 2
}

/// Whether this is a sensor, or a device that has some.
fn is_there(all: &BTreeMap<ThingId, One>, owners: &BTreeSet<[u8; 16]>, member: &Member) -> bool {
    match member {
        Member::Device(owner) => owners.contains(owner),
        Member::Thing(id) => all.get(id).is_some_and(|one| !one.is_gone),
    }
}

/// After a start, nobody knows the sensors of a device before its first visit. Only their
/// names have a colon.
fn is_unread(
    all: &BTreeMap<ThingId, One>,
    owners: &BTreeSet<[u8; 16]>,
    read: &BTreeMap<[u8; 16], (Duration, Duration)>,
    id: &ThingId,
) -> bool {
    let is_sensor = id.name.contains(':') && !all.contains_key(id);
    let read = read.get(&id.owner);
    let is_read = read.is_some_and(|(first, last)| *last >= *first + READ);
    is_sensor && owners.contains(&id.owner) && !is_read
}

/// As the alerts of the view. A sensor that is only looked at is never one.
fn needs_a_person(watch: &mut Watch, is_gone: bool, now: Duration) -> bool {
    let has_alerts = watch.purpose().limit.is_some() && !watch.purpose().is_quiet;
    let is_wrong = matches!(
        watch.state(now),
        Watched::Alert { .. } | Watched::Silent { .. } | Watched::Unproven
    );
    has_alerts && (is_gone || is_wrong)
}

/// For the same thing, so what was noticed until now still counts.
fn is_same(one: &Purpose, other: &Purpose) -> bool {
    (one.what_for, one.limit) == (other.what_for, other.limit)
}

#[cfg(test)]
mod tests;
