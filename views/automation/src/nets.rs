//! Keeps the nets, their plans, the kept views and the devices as Automation tells them, and what a person
//! wants to have saved, see docs/adr/0057-the-net-of-automations.md

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    AutomationRequest, FIRST_NET, KnownPlan, LastRun, MAX_DEVICES, MAX_NETS, MAX_PLANS,
    MAX_ROOM_VIEWS, Net, NetDevice, Parts, Plan, RoomView, Tag, in_parts,
};

use crate::words::plain;

/// How long the cell may take to save something.
const PATIENCE: Duration = Duration::from_secs(90);

/// What a change is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum About {
    /// The plan that the person makes or changes now.
    Draft,
    /// Whether the plan with this number runs.
    Runs(u32),
    /// The plan with this number goes.
    Gone(u32),
    /// The net that the person makes, changes or removes now.
    Net,
    /// The same for a view of the rooms.
    View,
}

/// Something that a person wants and that is not saved yet.
struct Change {
    id: u32,
    about: About,
    at: Duration,
}

/// The person wants to see now what a plan does.
struct Trial {
    number: u32,
    before: Option<LastRun>,
    at: Duration,
}

#[derive(Default)]
pub(crate) struct Nets {
    all: BTreeMap<u32, Net>,
    plans: BTreeMap<u32, KnownPlan>,
    views: BTreeMap<u32, RoomView>,
    devices: BTreeMap<[u8; 16], NetDevice>,
    parts: Parts,
    /// The one that is shown. Its number stays over a restart of the cell.
    open: Option<u32>,
    changes: Vec<Change>,
    trial: Option<Trial>,
    /// The plan that a person tried last, and when it ran.
    tried: Option<(u32, Duration)>,
    not_saved: Option<About>,
    zone: Option<&'static str>,
    /// There was something that makes no sense, or too much.
    pub has_ignored: bool,
}

impl Nets {
    /// The cell sends everything again, and no answer comes any more.
    pub fn clear(&mut self) {
        let lost = self.changes.last().map(|change| change.about);
        *self = Nets {
            open: self.open,
            zone: self.zone,
            not_saved: lost.or(self.not_saved),
            ..Nets::default()
        };
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn all(&self) -> impl Iterator<Item = (u32, &Net)> {
        self.all.iter().map(|(number, net)| (*number, net))
    }

    pub fn get(&self, number: u32) -> Option<&Net> {
        self.all.get(&number)
    }

    /// The net that is shown. Without a choice, the first one.
    pub fn open(&self) -> Option<(u32, &Net)> {
        let chosen = self.open.filter(|number| self.all.contains_key(number));
        let number = chosen.or_else(|| self.all.keys().next().copied())?;
        Some((number, self.all.get(&number)?))
    }

    pub fn choose(&mut self, number: u32) {
        self.open = Some(number);
    }

    /// The name of the open net. Before the cell has told it, there is the first one.
    pub fn name(&self) -> &str {
        self.open().map_or(FIRST_NET, |(_, net)| &net.name)
    }

    /// Whether the things of a device belong to the open net.
    pub fn has(&self, owner: &[u8; 16]) -> bool {
        let net = self.open().map(|(_, net)| net);
        net.is_none_or(|net| net.has(owner, self.tags_of(owner)))
    }

    /// An older device management does not tell of its devices.
    pub fn tags_of(&self, owner: &[u8; 16]) -> &[Tag] {
        self.devices.get(owner).map_or(&[], |device| &device.tags)
    }

    pub fn devices(&self) -> impl Iterator<Item = &NetDevice> {
        self.devices.values()
    }

    pub fn device(&self, owner: &[u8; 16]) -> Option<&NetDevice> {
        self.devices.get(owner)
    }

    pub fn plan(&self, number: u32) -> Option<&KnownPlan> {
        self.plans.get(&number)
    }

    pub fn is_full(&self) -> bool {
        self.plans.len() >= MAX_PLANS
    }

    pub fn plans(&self) -> impl Iterator<Item = &KnownPlan> {
        self.plans.values()
    }

    pub fn plans_of(&self, net: u32) -> impl Iterator<Item = &KnownPlan> {
        let all = self.plans.values();
        all.filter(move |known| known.plan.net == net)
    }

    /// One more part of a net. Returns its number once all of it is there.
    pub fn learn(&mut self, data: &[u8], last: bool) -> Option<u32> {
        let whole = self.parts.add::<(u32, Net)>(data, last)?;
        let Ok((number, net)) = whole else {
            self.has_ignored = true;
            return None;
        };
        let is_known = self.all.contains_key(&number);
        if !net.is_good() || !is_known && self.all.len() >= MAX_NETS {
            self.has_ignored = true;
            // What is known about it would be wrong now.
            self.remove(number);
            return None;
        }
        self.all.insert(number, net);
        Some(number)
    }

    pub fn remove(&mut self, number: u32) {
        self.all.remove(&number);
        self.plans.retain(|_, known| known.plan.net != number);
        self.views.retain(|_, view| view.net != number);
        self.open.take_if(|open| *open == number);
    }

    /// Returns whether it is one that can be shown.
    pub fn learn_plan(&mut self, known: KnownPlan) -> bool {
        let number = known.number;
        let is_known = self.plans.contains_key(&number);
        let is_good = known.plan.check().is_ok() && self.all.contains_key(&known.plan.net);
        if !is_good || !is_known && self.is_full() {
            self.has_ignored = true;
            self.remove_plan(number);
            return false;
        }
        let is_over = |trial: &mut Trial| trial.number == number && trial.before != known.last;
        if self.trial.take_if(is_over).is_some() {
            self.tried = known.last.map(|last| (number, last.at));
        }
        let old = self.plans.insert(number, known);
        // It was saved after all.
        let is_other = old.is_none_or(|old| old.plan != self.plans[&number].plan);
        if is_other {
            self.not_saved.take_if(|one| *one == About::Runs(number));
        }
        true
    }

    pub fn remove_plan(&mut self, number: u32) {
        self.plans.remove(&number);
        let is_it = |one: &About| matches!(one, About::Runs(of) | About::Gone(of) if *of == number);
        self.changes.retain(|change| !is_it(&change.about));
        self.not_saved.take_if(|one| is_it(one));
        self.trial.take_if(|trial| trial.number == number);
    }

    /// The views of all nets.
    pub fn views(&self) -> impl Iterator<Item = (u32, &RoomView)> {
        self.views.iter().map(|(number, view)| (*number, view))
    }

    pub fn view(&self, number: u32) -> Option<&RoomView> {
        self.views.get(&number)
    }

    pub fn learn_view(&mut self, number: u32, view: RoomView) {
        let is_known = self.views.contains_key(&number);
        let is_good = view.is_good() && self.all.contains_key(&view.net);
        if !is_good || !is_known && self.views.len() >= MAX_ROOM_VIEWS {
            self.has_ignored = true;
            self.views.remove(&number);
            return;
        }
        self.views.insert(number, view);
    }

    pub fn remove_view(&mut self, number: u32) {
        self.views.remove(&number);
    }

    pub fn learn_device(&mut self, device: NetDevice) {
        let is_known = self.devices.contains_key(&device.owner);
        if !is_known && self.devices.len() >= MAX_DEVICES {
            self.has_ignored = true;
            return;
        }
        let NetDevice {
            owner,
            name,
            mut tags,
        } = device;
        tags.retain(Tag::is_valid);
        let name: String = plain(&name).collect();
        self.devices.insert(owner, NetDevice { owner, name, tags });
    }

    pub fn remove_device(&mut self, owner: &[u8; 16]) {
        self.devices.remove(owner);
    }

    /// The messages that save a net.
    pub fn save(
        &mut self,
        id: u32,
        number: Option<u32>,
        net: &Net,
        now: Duration,
    ) -> Vec<AutomationRequest> {
        self.begin(id, About::Net, now);
        let parts = in_parts(net).into_iter();
        let parts = parts.map(|(data, last)| AutomationRequest::SaveNet {
            id,
            number,
            data,
            last,
        });
        parts.collect()
    }

    pub fn save_plan(
        &mut self,
        id: u32,
        about: About,
        number: Option<u32>,
        plan: Plan,
        now: Duration,
    ) -> AutomationRequest {
        self.begin(id, about, now);
        AutomationRequest::SavePlan { id, number, plan }
    }

    pub fn begin(&mut self, id: u32, about: About, at: Duration) {
        self.changes.push(Change { id, about, at });
        self.not_saved = None;
    }

    pub fn begin_trial(&mut self, number: u32, at: Duration) {
        let before = self.plan(number).and_then(|known| known.last);
        self.trial = Some(Trial { number, before, at });
    }

    /// Whether the run at this time was only a trial, so that nothing has happened.
    pub fn was_tried(&self, number: u32, at: Duration) -> bool {
        self.tried == Some((number, at))
    }

    pub fn is_tried(&self, number: u32) -> bool {
        let trial = self.trial.as_ref();
        trial.is_some_and(|trial| trial.number == number)
    }

    /// What it was about, if it was about a net or a plan.
    pub fn answered(&mut self, id: u32, is_saved: bool) -> Option<About> {
        let place = self.changes.iter().position(|change| change.id == id)?;
        let about = self.changes.remove(place).about;
        if !is_saved {
            self.not_saved = Some(about);
        }
        Some(about)
    }

    /// The numbers of those that got no answer in time.
    pub fn late(&self, now: Duration) -> Option<u32> {
        let is_late = |change: &&Change| now.saturating_sub(change.at) >= PATIENCE;
        self.changes.iter().find(is_late).map(|change| change.id)
    }

    pub fn tick(&mut self, now: Duration) {
        let is_late = |trial: &mut Trial| now.saturating_sub(trial.at) >= PATIENCE;
        self.trial.take_if(is_late);
    }

    pub fn is_saving(&self, about: About) -> bool {
        self.changes.iter().any(|change| change.about == about)
    }

    pub fn is_waiting(&self) -> bool {
        !self.changes.is_empty() || self.trial.is_some()
    }

    pub fn is_not_saved(&self, about: About) -> bool {
        self.not_saved == Some(about)
    }

    /// The person has seen it, or does something else.
    pub fn forget_failure(&mut self, about: About) {
        self.changes.retain(|change| change.about != about);
        self.forget_not_saved(about);
    }

    /// The same, but what is on its way still gets its answer.
    pub fn forget_not_saved(&mut self, about: About) {
        self.not_saved.take_if(|one| *one == about);
    }

    /// Returns whether it is another one than before.
    pub fn set_zone(&mut self, name: &'static str) -> bool {
        self.zone.replace(name) != Some(name)
    }

    pub fn zone(&self) -> Option<&'static str> {
        self.zone
    }
}
