//! Introduces two devices to each other: one of them may use one output of the
//! other one, also while EvolOS is off. Both have to hear of it, and of its end:
//! docs/adr/0050-devices-talk-directly.md

mod list;

use alloc::{boxed::Box, vec::Vec};
use core::time::Duration;
use evolos_device::{MAX_TARGETS, Name, Permit, PublicKey, Refusal, Right, Target};
use evolos_protocol::{DeviceProblem, DevicesEvent, Introduction, IntroductionState};

use crate::{
    desk::{NOBODY, is_of_another},
    device::{Device, Wish, introducing::Neighbors, is_name, is_same},
    devices::{Devices, Output, failed},
};

use list::{BOTH, Entry, Sides, Trouble};

/// What the devices are asked for a new introduction, one after the other.
#[derive(Clone)]
enum Step {
    /// What the first device uses already.
    Look,
    /// Something under this name should be gone already.
    Clear(Name),
    Permit,
    Target,
}

/// A person waits for this one.
struct Running {
    id: u32,
    what: Introduction,
    step: Step,
    /// The device has been asked.
    is_waiting: bool,
    /// It is the second try.
    is_again: bool,
    cleared: usize,
    /// Which devices can have it already.
    owes: Sides,
    /// If it is not a new one.
    before: Option<IntroductionState>,
}

#[derive(Default)]
pub struct Introducing {
    all: Vec<Entry>,
    running: Option<Running>,
}

impl Introducing {
    /// Another manager goes on now, so nobody here finishes what a person waits
    /// for.
    pub fn stopped(&self) -> Option<DevicesEvent> {
        let running = self.running.as_ref();
        running.map(|it| not_introduced(it.id, None, DeviceProblem::Passive))
    }

    /// The chat here is gone. See [`NOBODY`].
    pub fn chat_lost(&mut self) {
        let running = self.running.iter_mut();
        for one in running.filter(|one| !is_of_another(one.id)) {
            one.id = NOBODY;
        }
    }

    /// Whether a person waits for one.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn is_running_on(&self, device: PublicKey) -> bool {
        let mut running = self.running.iter();
        running.any(|it| it.what.asks == device || it.what.acts == device)
    }

    fn begin(&mut self, id: u32, what: Introduction) {
        let index = self.position(&what);
        let before = index.map(|index| self.all[index].state);
        let index = index.unwrap_or_else(|| {
            let entry = Entry::new(what, IntroductionState::Beginning);
            self.all.push(entry);
            self.all.len() - 1
        });
        let entry = &mut self.all[index];
        entry.state = IntroductionState::Beginning;
        entry.forget_answers();
        self.running = Some(Running {
            id,
            what: entry.what.clone(),
            step: Step::Look,
            is_waiting: false,
            is_again: false,
            cleared: 0,
            owes: Sides::default(),
            before,
        });
    }

    /// The introduction that runs did not work. What the devices can have of it
    /// is taken back.
    fn fail(&mut self, (device, problem): Trouble) -> Option<DevicesEvent> {
        let running = self.running.take()?;
        let index = self.position(&running.what)?;
        let entry = &mut self.all[index];
        let mut owes = running.owes;
        entry.forget_answers();
        match running.before {
            Some(IntroductionState::Lost) => entry.state = IntroductionState::Lost,
            before => {
                if let Some(IntroductionState::Ending { asks, acts }) = before {
                    owes.asks |= asks;
                    owes.acts |= acts;
                }
                entry.end(owes);
            }
        }
        Some(not_introduced(running.id, device, problem))
    }

    /// What still has to end on this device. `None` if nothing does, or if it
    /// has to wait.
    fn next_end(&self, device: PublicKey) -> Option<Wish> {
        self.all.iter().find_map(|entry| {
            let (what, ends) = (&entry.what, entry.ends());
            if ends.asks && what.asks == device {
                // With the cable, somebody can have given this name to
                // something else.
                return Some(match entry.has_target {
                    None => Wish::Targets,
                    Some(_) => Wish::RemoveTarget(short(&what.name)),
                });
            }
            let is_free = !self.is_permit_used(what, &[IntroductionState::Beginning]);
            (ends.acts && what.acts == device && is_free).then(|| Wish::Forbid(permit(what)))
        })
    }

    /// This device gets a new address of another one.
    fn moves(&mut self, asks: PublicKey, target: &Target, now: Duration) {
        let mut all = self.all.iter_mut();
        let entry = all.find(|entry| entry.what.asks == asks && entry.is_mine(target));
        if let Some(entry) = entry {
            entry.moves(target.ipv4, now);
        }
    }

    /// What has to be compared on this device.
    fn next_look(&self, device: PublicKey) -> Option<Wish> {
        let mut used = self.all.iter().filter(|entry| {
            matches!(
                entry.state,
                IntroductionState::Known | IntroductionState::Lost
            )
        });
        used.find_map(|entry| {
            if entry.what.asks == device && entry.has_target.is_none() {
                return Some(Wish::Targets);
            }
            (entry.what.acts == device && entry.has_permit.is_none()).then_some(Wish::Permits)
        })
    }
}

impl Devices {
    /// A person agreed that one device uses an output of another one.
    pub(crate) fn introduce(&mut self, id: u32, what: Introduction) -> Vec<Output> {
        if let Err((device, problem)) = self.can_introduce(&what) {
            return Vec::from([Output::Chat(not_introduced(id, device, problem))]);
        }
        self.introducing.begin(id, what);
        self.introducing.tell()
    }

    fn device(&self, key: PublicKey) -> Option<&Device> {
        self.all.iter().find(|device| device.key == key)
    }

    /// What is wrong without asking the devices.
    fn can_introduce(&self, what: &Introduction) -> Result<(), Trouble> {
        if what.asks == what.acts {
            return Err((None, DeviceProblem::SameDevice));
        }
        for key in [what.asks, what.acts] {
            let device = self.device(key);
            let device = device.ok_or((Some(key), DeviceProblem::UnknownDevice))?;
            if !device.rights.develop {
                return Err((Some(key), DeviceProblem::Missing(Right::Develop)));
            }
            let result = device.can_be_introduced();
            result.map_err(|problem| (Some(key), problem))?;
        }
        let (asks, acts) = (Some(what.asks), Some(what.acts));
        if !is_name(&what.name) {
            return Err((asks, DeviceProblem::Refused(Refusal::Name)));
        }
        let output = self.device(what.acts).map(|it| it.output(&what.function));
        if let Some(Err(problem)) = output {
            return Err((acts, problem));
        }
        if self.introducing.is_running() {
            return Err((None, DeviceProblem::Busy));
        }
        for key in [what.asks, what.acts] {
            if self.updating.has_turn(key) || self.moves.is_on(key) {
                return Err((Some(key), DeviceProblem::Busy));
            }
        }
        if let Some(index) = self.introducing.position(what)
            && self.introducing.all[index].state == IntroductionState::Known
        {
            return Err((asks, DeviceProblem::AlreadyIntroduced));
        }
        if self
            .device(what.asks)
            .is_some_and(|device| device.has_function(&what.name))
        {
            return Err((asks, DeviceProblem::NameTaken));
        }
        self.introducing.has_room(what)
    }

    /// The devices hear of it as soon as they can be reached.
    pub(crate) fn end_introduction(&mut self, id: u32, what: &Introduction) -> Vec<Output> {
        let Some(index) = self.introducing.position(what) else {
            return failed(id, DeviceProblem::UnknownIntroduction);
        };
        let entry = &mut self.introducing.all[index];
        if !entry.is_ending() {
            entry.end(BOTH);
            entry.forget_answers();
        }
        let is_it = |running: &mut Running| running.what == entry.what;
        let stopped = self.introducing.running.take_if(is_it);
        let answer = stopped
            .map(|running| not_introduced(running.id, None, DeviceProblem::UnknownIntroduction));
        let mut outputs = self.introducing.tell();
        outputs.extend(answer.map(Output::Chat));
        outputs.push(Output::Chat(DevicesEvent::Done { id }));
        outputs
    }

    /// This device has left the list and hears nothing any more. The others
    /// have to forget it.
    pub(crate) fn end_introductions_of(&mut self, gone: PublicKey) -> Vec<Output> {
        for entry in &mut self.introducing.all {
            if entry.has(gone) {
                let ends = if entry.is_ending() {
                    entry.ends()
                } else {
                    entry.forget_answers();
                    BOTH
                };
                entry.end(Sides {
                    asks: ends.asks && entry.what.asks != gone,
                    acts: ends.acts && entry.what.acts != gone,
                });
            }
        }
        let is_running = self.introducing.is_running_on(gone);
        let stopped = self.introducing.running.take_if(|_| is_running);
        let answer = stopped
            .map(|running| not_introduced(running.id, Some(gone), DeviceProblem::UnknownDevice));
        let mut outputs = self.introducing.tell();
        outputs.extend(answer.map(Output::Chat));
        outputs
    }

    /// Does the next step of all introductions. `can_send` is false while no
    /// device can be reached.
    pub fn go_on_introducing(&mut self, can_send: bool, now: Duration) -> Vec<Output> {
        // The active manager does all of it, also what began here.
        if self.is_passive() {
            return Vec::new();
        }
        for device in &mut self.all {
            if device.take_news() {
                self.introducing.doubt(device.key);
            }
        }
        let mut outputs = Vec::new();
        loop {
            self.introducing.settle();
            outputs.extend(self.introducing.tell());
            outputs.extend(self.hear(now));
            if can_send && !self.is_fixed() {
                outputs.extend(self.ask_by_itself(now));
            }
            outputs.extend(self.ask_for_person(now));
            // A wish can fail before it is sent.
            if !self.all.iter().any(Device::has_heard) {
                return outputs;
            }
        }
    }

    /// When [`Devices::go_on_introducing`] has something to do at the latest.
    pub(crate) fn introducing_deadline(&self) -> Option<Duration> {
        if self.is_passive() {
            return None;
        }
        if self.all.iter().any(Device::has_heard) {
            return Some(Duration::ZERO);
        }
        if self.is_fixed() {
            return None;
        }
        let next = self.all.iter().filter_map(|one| self.next_by_itself(one));
        next.map(|(due, _)| due).min()
    }

    /// Takes the answers of the devices.
    fn hear(&mut self, now: Duration) -> Vec<Output> {
        let mut outputs = Vec::new();
        for index in 0..self.all.len() {
            let device = &mut self.all[index];
            let Some(heard) = device.take_heard() else {
                continue;
            };
            let key = device.key;
            match &heard {
                Ok(heard) => self.introducing.learn(key, heard),
                // Nobody knows any more what it has.
                Err(_) => self.introducing.doubt(key),
            }
            let running = self.introducing.running.as_ref();
            let is_for_person = running.is_some_and(|it| it.is_waiting && it.asked() == key);
            let answer = if is_for_person {
                self.run_on(heard)
            } else {
                if heard.is_err() {
                    self.all[index].ask_later(now);
                }
                None
            };
            self.introducing.settle();
            outputs.extend(self.introducing.tell());
            outputs.extend(answer.map(Output::Chat));
        }
        outputs
    }

    /// The device has answered to the step of the introduction that runs.
    /// Returns what became of it once that is known.
    fn run_on(&mut self, heard: Result<Neighbors, DeviceProblem>) -> Option<DevicesEvent> {
        let running = self.introducing.running.as_mut()?;
        running.is_waiting = false;
        let is_again = core::mem::take(&mut running.is_again);
        let asked = running.asked();
        let neighbors = match heard {
            Ok(neighbors) => neighbors,
            Err(DeviceProblem::Refused(Refusal::UnknownName))
                if matches!(running.step, Step::Clear(_)) =>
            {
                // It is gone already.
                running.step = Step::Look;
                return None;
            }
            // The name itself is fine, so a function has it that nobody saw yet.
            Err(DeviceProblem::Refused(Refusal::Name)) => {
                let taken = (Some(asked), DeviceProblem::NameTaken);
                return self.introducing.fail(taken);
            }
            Err(problem) => {
                running.doubt(&problem);
                if !is_again && self.is_worth_a_try(&problem) {
                    let running = self.introducing.running.as_mut()?;
                    running.is_again = true;
                    return None;
                }
                return self.introducing.fail((Some(asked), problem));
            }
        };
        match (&running.step, neighbors) {
            (Step::Look | Step::Clear(_), Neighbors::Targets(targets)) => {
                match self.after_look(&targets) {
                    Ok(step) => {
                        let running = self.introducing.running.as_mut()?;
                        running.cleared += usize::from(matches!(step, Step::Clear(_)));
                        running.step = step;
                        None
                    }
                    Err(problem) => self.introducing.fail((Some(asked), problem)),
                }
            }
            (Step::Permit, _) => {
                running.owes.acts = true;
                running.step = Step::Target;
                None
            }
            (Step::Target, _) => {
                let running = self.introducing.running.take()?;
                let index = self.introducing.position(&running.what)?;
                self.introducing.all[index].state = IntroductionState::Known;
                Some(DevicesEvent::Done { id: running.id })
            }
            _ => self
                .introducing
                .fail((Some(asked), DeviceProblem::Nonsense)),
        }
    }

    /// To send the same once more does no harm.
    fn is_worth_a_try(&self, problem: &DeviceProblem) -> bool {
        match problem {
            DeviceProblem::Unconfirmed | DeviceProblem::Refused(Refusal::NotLeading { .. }) => true,
            // An old one can still have the place.
            DeviceProblem::Refused(Refusal::TooManyPermits) => {
                let running = self.introducing.running.as_ref();
                running.is_some_and(|running| {
                    let mut all = self.introducing.all.iter();
                    all.any(|entry| entry.ends().acts && entry.what.acts == running.what.acts)
                })
            }
            _ => false,
        }
    }

    /// The first device has these targets. Says how to go on.
    fn after_look(&self, targets: &[Target]) -> Result<Step, DeviceProblem> {
        let Some(running) = &self.introducing.running else {
            return Err(DeviceProblem::UnknownIntroduction);
        };
        let what = &running.what;
        if let Some(device) = self.device(what.asks) {
            // Only now it has said which one it runs.
            device.can_be_introduced()?;
        }
        let over = |target: &&Target| {
            let mut all = self.introducing.all.iter();
            all.any(|entry| {
                entry.what.asks == what.asks && entry.ends().asks && entry.is_mine(target)
            })
        };
        if running.cleared < MAX_TARGETS
            && let Some(old) = targets.iter().find(over)
        {
            return Ok(Step::Clear(old.name.clone()));
        }
        let mut has_name = false;
        for target in targets {
            let is_it = target.key == what.acts && is_same(&target.function, &what.function);
            match (is_same(&target.name, &what.name), is_it) {
                (true, true) => has_name = true,
                (true, false) => return Err(DeviceProblem::NameTaken),
                (false, true) => return Err(DeviceProblem::AlreadyIntroduced),
                (false, false) => {}
            }
        }
        if !has_name && targets.len() >= MAX_TARGETS {
            return Err(DeviceProblem::Refused(Refusal::TooManyTargets));
        }
        Ok(Step::Permit)
    }

    fn ask_for_person(&mut self, now: Duration) -> Vec<Output> {
        let Some(running) = self.introducing.running.as_ref() else {
            return Vec::new();
        };
        let key = running.asked();
        let is_asked = self.device(key).is_none_or(Device::is_asked);
        if running.is_waiting || is_asked {
            return Vec::new();
        }
        let what = &running.what;
        let wish = match &running.step {
            Step::Look => Ok(Wish::Targets),
            Step::Clear(name) => Ok(Wish::RemoveTarget(name.clone())),
            Step::Permit => Ok(Wish::Permit(permit(what))),
            Step::Target => self.target(what),
        };
        match wish {
            Ok(wish) => {
                if let Some(running) = &mut self.introducing.running {
                    running.is_waiting = true;
                }
                self.with(key, |device| device.ask_neighbors(wish, now))
            }
            Err(problem) => {
                let trouble = (Some(what.acts), problem);
                let answer = self.introducing.fail(trouble);
                let mut outputs = self.introducing.tell();
                outputs.extend(answer.map(Output::Chat));
                outputs
            }
        }
    }

    /// What the first device has to know about the output.
    fn target(&self, what: &Introduction) -> Result<Wish, DeviceProblem> {
        let device = self.device(what.acts).ok_or(DeviceProblem::UnknownDevice)?;
        let safe = device.output(&what.function)?;
        let (ipv6, ipv4) = device.home_addresses();
        if ipv6.is_none() && ipv4.is_none() {
            return Err(DeviceProblem::Unreachable);
        }
        Ok(Wish::SetTarget(Box::new(Target {
            name: short(&what.name),
            key: what.acts,
            ipv6,
            ipv4,
            function: short(&what.function),
            safe,
        })))
    }

    /// Asks the devices what nobody waits for.
    fn ask_by_itself(&mut self, now: Duration) -> Vec<Output> {
        let mut outputs = Vec::new();
        for index in 0..self.all.len() {
            let device = &self.all[index];
            if let Some((due, wish)) = self.next_by_itself(device)
                && now >= due
            {
                let key = device.key;
                if let Wish::SetTarget(target) = &wish {
                    self.introducing.moves(key, target, now);
                }
                outputs.extend(self.with(key, |device| device.ask_neighbors(wish, now)));
            }
        }
        outputs
    }

    /// And from when on.
    fn next_by_itself(&self, device: &Device) -> Option<(Duration, Wish)> {
        let due = device.is_free_from()?;
        if let Some(end) = self.introducing.next_end(device.key) {
            return Some((due, end));
        }
        // Only an end needs no right and does not wait for new firmware.
        if !device.rights.develop || device.is_updating() {
            return None;
        }
        if let Some(look) = self.introducing.next_look(device.key) {
            return Some((due, look));
        }
        let (from, wish) = self.next_address(device.key)?;
        Some((due.max(from), wish))
    }

    /// The other device has a new address, and this one looks only at the old
    /// one. Not more often than needed, because each time the output goes back
    /// to its safe state.
    fn next_address(&self, asks: PublicKey) -> Option<(Duration, Wish)> {
        let all = self.introducing.all.iter().filter_map(|entry| {
            let is_known = entry.state == IntroductionState::Known && entry.what.asks == asks;
            let old = entry.looks_at.filter(|_| is_known)?;
            let acts = self.device(entry.what.acts)?;
            let wish = self.target(&entry.what).ok()?;
            let from = entry.can_move_from(acts.home_addresses().1);
            acts.has_moved_from(old).then_some((from, wish))
        });
        // One that moves all the time must not hold up the others.
        all.min_by_key(|(from, _)| *from)
    }
}

impl Running {
    /// Whose turn it is.
    fn asked(&self) -> PublicKey {
        match self.step {
            Step::Look | Step::Clear(_) | Step::Target => self.what.asks,
            Step::Permit => self.what.acts,
        }
    }

    /// After this problem, the device can still have done it.
    fn doubt(&mut self, problem: &DeviceProblem) {
        if matches!(
            problem,
            DeviceProblem::Unconfirmed | DeviceProblem::Nonsense
        ) {
            match self.step {
                Step::Permit => self.owes.acts = true,
                Step::Target => self.owes.asks = true,
                Step::Look | Step::Clear(_) => {}
            }
        }
    }
}

/// The names were checked before, so none is too long.
fn short(name: &str) -> Name {
    name.try_into().unwrap_or_default()
}

fn permit(what: &Introduction) -> Permit {
    Permit {
        key: what.asks,
        function: short(&what.function),
    }
}

pub fn not_introduced(id: u32, device: Option<PublicKey>, problem: DeviceProblem) -> DevicesEvent {
    DevicesEvent::NotIntroduced {
        id,
        device,
        problem,
    }
}
