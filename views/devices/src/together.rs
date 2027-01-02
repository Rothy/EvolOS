//! What a device can use of other devices, also while EvolOS is off. A person
//! allows it and ends it here, see docs/adr/0050-devices-talk-directly.md

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_device::{MAX_NAME, MAX_PERMITS, MAX_TARGETS, PublicKey, Refusal, Right};
use evolos_elements::{editor::Editor, flow::Scroll};
use evolos_protocol::{
    DeviceProblem, DevicesRequest, Harm, Introduction, IntroductionInfo, IntroductionState, Update,
};

use crate::{
    Action, Devices, Field, explain,
    setup::{Draft, NAME_RULE, is_name},
    state::{Device, Question, is_output},
    words::in_order,
};

mod view;

/// The first firmware with which both sides of this work well.
const FIRMWARE: [u32; 3] = [0, 6, 4];
/// Nobody has to search in so few devices.
const FEW: usize = 6;

/// What a person has chosen in the dialog so far.
pub(crate) struct Choice {
    pub search: Editor,
    asks: Option<PublicKey>,
    acts: Option<PublicKey>,
    function: Option<String>,
    /// Is set up again as it was, because a device lost it.
    repairs: Option<Introduction>,
    /// The question is whether to end this one.
    ends: Option<Introduction>,
    /// Where the list of devices was before one of them was chosen.
    list: Scroll,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            search: Editor::line(40),
            asks: None,
            acts: None,
            function: None,
            repairs: None,
            ends: None,
            list: Scroll::default(),
        }
    }
}

impl Choice {
    pub fn ending(&self) -> Option<&Introduction> {
        self.ends.as_ref()
    }

    #[cfg(test)]
    pub fn function(&self) -> Option<&str> {
        self.function.as_deref()
    }

    /// The device whose outputs are shown.
    pub fn acts(&self) -> Option<PublicKey> {
        self.acts
    }
}

/// What a device does when two of them work together.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Asks,
    Acts,
}

/// Why a device cannot be introduced to another one now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Obstacle {
    /// It does not know EvolOS any more.
    Stranger,
    Right,
    Unseen,
    Away,
    Firmware,
    Updating,
    /// It uses as many outputs as it can.
    UsesFull,
    /// Its outputs are used by as many as it can remember.
    UsedFull,
}

impl Obstacle {
    /// For a row in a list.
    const fn short(self) -> &'static str {
        match self {
            Obstacle::Stranger => "Does not accept EvolOS any more",
            Obstacle::Right => "Turn on \"Change the setup\" on its page",
            Obstacle::Unseen => "Accept its functions on its page first",
            Obstacle::Away => "Not connected",
            Obstacle::Firmware => "Needs firmware 0.6.4 or newer",
            Obstacle::Updating => "Gets new firmware now",
            Obstacle::UsesFull | Obstacle::UsedFull => "Has no room for more",
        }
    }

    /// What to do about it.
    fn advice(self, name: &str) -> String {
        match self {
            Obstacle::Stranger => {
                format!("{name} does not accept EvolOS any more. Pair it again by USB.")
            }
            Obstacle::Right => format!("Turn on \"Change the setup\" for {name} first."),
            Obstacle::Unseen => {
                format!("Look at the functions of {name} on its page first, and accept them.")
            }
            Obstacle::Away => format!("{name} is not connected. Is it switched on?"),
            Obstacle::Firmware => format!(
                "{name} needs firmware 0.6.4 or newer. Look under \"New firmware\" on its page."
            ),
            Obstacle::Updating => {
                format!("{name} gets new firmware now. Try again when it is back.")
            }
            Obstacle::UsesFull => format!(
                "{name} can use {MAX_TARGETS} outputs of other devices, and has no room for \
                 more. End one of them first."
            ),
            Obstacle::UsedFull => format!(
                "{name} can let others use its outputs {MAX_PERMITS} times, and has no room for \
                 more. End one of these on its page first."
            ),
        }
    }
}

/// Without a contact since the start nobody knows the version. The service looks
/// again before it begins.
fn is_new_enough(firmware: &str) -> bool {
    let mut parts = firmware
        .split(|letter: char| !letter.is_ascii_digit())
        .map(|part| part.parse().unwrap_or(0));
    let version: [u32; 3] = core::array::from_fn(|_| parts.next().unwrap_or(0));
    firmware.is_empty() || version >= FIRMWARE
}

/// How an output stands that was chosen before: in a row of the list, and as the
/// reason why it cannot be chosen once more. What ends can be allowed again.
fn chosen_before(name: &str, state: IntroductionState) -> (String, Option<String>) {
    match state {
        IntroductionState::Beginning => (
            "Both devices are being told of this now".into(),
            Some("Both devices are being told of this now. Wait a moment.".into()),
        ),
        IntroductionState::Known => (
            format!("{name} can use this already"),
            Some(why_not(Some(name), &DeviceProblem::AlreadyIntroduced)),
        ),
        IntroductionState::Lost => (
            "Select \"Set up again\" on the page".into(),
            Some(format!(
                "{name} cannot use this output now. Select \"Set up again\" on its page."
            )),
        ),
        IntroductionState::Ending { .. } => {
            ("This is ending. You can allow it again.".into(), None)
        }
    }
}

/// Why it did not work, for the device with the problem.
fn why_not(name: Option<&str>, problem: &DeviceProblem) -> String {
    let Some(name) = name else {
        return match problem {
            DeviceProblem::Busy => {
                "EvolOS introduces two other devices now. Try again in a moment.".into()
            }
            _ => explain(problem),
        };
    };
    match problem {
        DeviceProblem::Missing(Right::Develop) => Obstacle::Right.advice(name),
        DeviceProblem::Changed => Obstacle::Unseen.advice(name),
        DeviceProblem::Unreachable => Obstacle::Away.advice(name),
        DeviceProblem::OldFirmware | DeviceProblem::Refused(Refusal::NotUnderstood) => {
            Obstacle::Firmware.advice(name)
        }
        DeviceProblem::Refused(Refusal::TooManyTargets) => Obstacle::UsesFull.advice(name),
        DeviceProblem::Refused(Refusal::TooManyPermits) => Obstacle::UsedFull.advice(name),
        DeviceProblem::Busy => format!("{name} has too much to do now. Try again in a moment."),
        DeviceProblem::Unconfirmed => {
            format!("{name} did not answer, so this did not work. Try again.")
        }
        DeviceProblem::NameTaken => {
            format!("Something on {name} has this name already. Choose another one.")
        }
        DeviceProblem::Refused(Refusal::Name) => {
            format!("{name} does not take this name. Choose another one.")
        }
        DeviceProblem::AlreadyIntroduced => format!("{name} can use this output already."),
        DeviceProblem::UnknownFunction
        | DeviceProblem::NotAnOutput
        | DeviceProblem::Refused(Refusal::UnknownName | Refusal::NotAnOutput | Refusal::Bus) => {
            format!("{name} does not have this output any more.")
        }
        DeviceProblem::Refused(Refusal::NotAllowed(_)) => format!(
            "{name} itself does not let EvolOS change its setup. Only its cable can change that."
        ),
        DeviceProblem::Refused(Refusal::NotSaved) => format!("{name} could not save this."),
        DeviceProblem::Refused(Refusal::NotLeading { .. }) => {
            format!("{name} obeys another EvolOS now.")
        }
        DeviceProblem::Refused(_) => format!("{name} refused this."),
        _ => explain(problem),
    }
}

/// What the service says.
impl Devices {
    pub(crate) fn show_introduction(&mut self, info: IntroductionInfo) {
        let mut all = self.introductions.values_mut();
        if let Some(old) = all.find(|one| one.introduction == info.introduction) {
            old.state = info.state;
            return;
        }
        self.introductions.insert(self.next_introduction, info);
        self.next_introduction = self.next_introduction.wrapping_add(1);
    }

    pub(crate) fn introduction_ended(&mut self, ended: &Introduction) {
        self.introductions
            .retain(|_, one| one.introduction != *ended);
        let Choice { repairs, ends, .. } = &self.draft.uses;
        let is_open = [repairs, ends]
            .iter()
            .any(|one| one.as_ref() == Some(ended));
        if is_open && self.draft.saving.is_none() {
            self.close_dialog();
        }
    }

    pub(crate) fn not_introduced(
        &mut self,
        id: u32,
        device: Option<PublicKey>,
        problem: &DeviceProblem,
    ) -> bool {
        let why = why_not(device.and_then(|key| self.name(key)), problem);
        if self.draft.saving == Some(id) {
            // The reason is at the top.
            self.dialog = Scroll::default();
        }
        self.answered(id, Some(why))
    }

    /// One device of an introduction can go. The service says what becomes of
    /// it, but nothing shows it once both are gone.
    pub(crate) fn introductions_without(&mut self, key: PublicKey, name: Option<String>) {
        let mut all = take(&mut self.introductions);
        all.retain(|_, one| {
            let Introduction { asks, acts, .. } = one.introduction;
            self.device(asks).is_some() || self.device(acts).is_some()
        });
        self.introductions = all;
        if self.question != Some(Question::Use) {
            return;
        }
        let uses = &mut self.draft.uses;
        if uses.asks == Some(key) {
            // There is nothing left to choose for. The page that is open says
            // what became of a wish.
            self.close_dialog();
        } else if uses.acts == Some(key) && self.draft.saving.is_some() {
            // Nothing of it may be left for the next device.
            *uses = Choice {
                asks: uses.asks,
                ..Choice::default()
            };
        } else if uses.acts == Some(key) {
            self.close_dialog();
            self.ask_use();
            self.draft.problem = match name {
                Some(name) => format!("{name} was removed from the list."),
                None => explain(&DeviceProblem::UnknownDevice),
            };
        }
    }
}

/// What the view knows about it.
impl Devices {
    fn name(&self, key: PublicKey) -> Option<&str> {
        self.device(key).map(|device| device.info.name.as_str())
    }

    /// Those that take a place on the device. What ends makes room for a new one.
    fn kept(&self, key: PublicKey, side: Side) -> impl Iterator<Item = &Introduction> {
        let all = self.introductions.values().filter(move |one| {
            let owner = match side {
                Side::Asks => one.introduction.asks,
                Side::Acts => one.introduction.acts,
            };
            owner == key && can_end(one.state)
        });
        all.map(|one| &one.introduction)
    }

    /// Why this device can use no output of another one now, although it can be set up. A
    /// model may hear it, so it has no name.
    pub(crate) fn can_use_another(&self, key: PublicKey) -> Result<(), String> {
        let device = self.device(key).ok_or("This device is gone.")?;
        match self.obstacle(device, Side::Asks, None) {
            Some(obstacle) => Err(obstacle.advice("This device")),
            None => Ok(()),
        }
    }

    /// The only output of another device that this one uses, or the other way round. With
    /// `lost`, only what a device does not have any more.
    pub(crate) fn only_use(&self, key: PublicKey, lost: bool) -> Result<u32, String> {
        let is_meant = |(_, info): &(&u32, &IntroductionInfo)| {
            let one = &info.introduction;
            let is_lost = info.state == IntroductionState::Lost;
            (one.asks == key || one.acts == key) && can_end(info.state) && (is_lost || !lost)
        };
        let mut all = self.introductions.iter().filter(is_meant);
        match (all.next(), all.next()) {
            (Some((number, _)), None) => Ok(*number),
            (None, _) if lost => Err("Nothing between this device and others is lost.".into()),
            (None, _) => Err("This device works with no other one.".into()),
            (Some(_), Some(_)) => {
                Err("This device works with several others. Choose one on its page.".into())
            }
        }
    }

    fn obstacle(
        &self,
        device: &Device,
        side: Side,
        repairs: Option<&Introduction>,
    ) -> Option<Obstacle> {
        let info = &device.info;
        let kept = self.kept(info.key, side);
        let count = kept.filter(|one| Some(*one) != repairs).count();
        let (most, full) = match side {
            Side::Asks => (MAX_TARGETS, Obstacle::UsesFull),
            Side::Acts => (MAX_PERMITS, Obstacle::UsedFull),
        };
        let is_updating = matches!(
            info.update,
            Update::Sending { .. } | Update::Starting { .. }
        );
        let all = [
            (info.is_refused, Obstacle::Stranger),
            (!info.rights.develop, Obstacle::Right),
            (device.changed.is_some(), Obstacle::Unseen),
            (is_updating, Obstacle::Updating),
            (!info.is_connected, Obstacle::Away),
            (!is_new_enough(&info.firmware), Obstacle::Firmware),
            (count >= most, full),
        ];
        let mut all = all.into_iter();
        all.find(|(is_there, _)| *is_there).map(|(_, one)| one)
    }

    /// Other devices with an output that fit the search. Those that can be used
    /// now come first, then the names in order.
    fn candidates(&self, uses: &Choice) -> Vec<(&Device, Option<Obstacle>)> {
        let text = uses.search.text().to_lowercase();
        let words: Vec<&str> = text.split_whitespace().collect();
        let mut found: Vec<_> = self
            .others(uses.asks)
            .filter(|device| words.iter().all(|word| device.has(word)))
            .map(|device| (device, self.obstacle(device, Side::Acts, None)))
            .collect();
        found.sort_by_cached_key(|(device, obstacle)| {
            (obstacle.is_some(), in_order(&device.info.name))
        });
        found
    }

    fn others(&self, asks: Option<PublicKey>) -> impl Iterator<Item = &Device> {
        let all = self.all.iter();
        all.filter(move |device| Some(device.info.key) != asks && device.has_outputs())
    }

    fn is_searched(&self, uses: &Choice) -> bool {
        // What is written there still filters.
        self.others(uses.asks).count() > FEW || !uses.search.text().is_empty()
    }

    /// What Enter in the search opens.
    pub(crate) fn first_candidate(&self) -> Option<Action> {
        let found = self.candidates(&self.draft.uses);
        let (device, _) = found.first().filter(|(_, obstacle)| obstacle.is_none())?;
        Some(Action::UseDevice(device.info.key))
    }

    /// How it stands if the output was chosen before. One that ends can be there
    /// beside its successor.
    fn state_of_use(
        &self,
        asks: PublicKey,
        acts: PublicKey,
        function: &str,
    ) -> Option<IntroductionState> {
        let all = self.introductions.values().filter(|one| {
            let one = &one.introduction;
            let is_pair = one.asks == asks && one.acts == acts;
            is_pair && one.function.eq_ignore_ascii_case(function)
        });
        all.map(|one| one.state).max_by_key(|&state| can_end(state))
    }

    fn is_free(&self, asks: &Device, name: &str) -> bool {
        let is_same = |other: &str| other.eq_ignore_ascii_case(name);
        let mut functions = asks.functions.iter();
        let is_own = functions.any(|one| is_same(&one.function.name));
        let mut kept = self.kept(asks.info.key, Side::Asks);
        !is_own && !kept.any(|one| is_same(&one.name))
    }

    /// The name of the output, or one that is close to it.
    fn suggested(&self, asks: &Device, acts: &Device, function: &str) -> String {
        let with_device = format!("{} {function}", acts.info.name);
        let numbered = (2..).map(|number| {
            let end = format!(" {number}");
            let mut name = String::from(function);
            while name.len() + end.len() > MAX_NAME {
                name.pop();
            }
            name + &end
        });
        let mut all = [String::from(function), with_device]
            .into_iter()
            .chain(numbered.take(MAX_NAME));
        all.find(|name| is_name(name) && self.is_free(asks, name))
            .unwrap_or_default()
    }
}

/// What a person does.
impl Devices {
    pub(crate) fn ask_use(&mut self) {
        let ready = self
            .current()
            .filter(|device| self.obstacle(device, Side::Asks, None).is_none());
        let Some(asks) = ready.map(|device| device.info.key) else {
            return;
        };
        self.draft = Draft::default();
        self.draft.uses.asks = Some(asks);
        self.ask(Question::Use);
        if self.is_searched(&self.draft.uses) {
            self.focus = Some(Action::Write(Field::Find));
        }
    }

    pub(crate) fn use_device(&mut self, key: PublicKey) {
        let is_open = self.question == Some(Question::Use) && self.draft.saving.is_none();
        let device = self.device(key).filter(|_| is_open);
        if device.is_none_or(|device| self.obstacle(device, Side::Acts, None).is_some()) {
            return;
        }
        self.draft.problem.clear();
        self.draft.uses.acts = Some(key);
        self.draft.uses.function = None;
        self.draft.uses.list = take(&mut self.dialog);
        self.focus = Some(Action::Cancel);
    }

    /// The output at this place of the chosen device.
    pub(crate) fn use_output(&mut self, place: usize) {
        let Choice { asks, acts, .. } = &self.draft.uses;
        let (Some(asks), Some(acts)) = (asks, acts) else {
            return;
        };
        let (Some(asks), Some(acts)) = (self.device(*asks), self.device(*acts)) else {
            return;
        };
        let one = acts.functions.get(place).map(|one| &one.function);
        let Some(function) = one.filter(|one| is_output(one)) else {
            return;
        };
        let function = function.name.as_str();
        let state = self.state_of_use(asks.info.key, acts.info.key, function);
        if state.is_some_and(can_end) {
            return;
        }
        let (name, function) = (self.suggested(asks, acts, function), function.into());
        self.note_asked(acts.info.key, place);
        self.draft.problem.clear();
        self.draft.name.set(&name);
        self.draft.uses.function = Some(function);
        self.dialog = Scroll::default();
        // Enter alone allows nothing.
        self.focus = Some(Action::Cancel);
    }

    /// To what was chosen before.
    pub(crate) fn step_back(&mut self) {
        let uses = &mut self.draft.uses;
        if self.draft.saving.is_some() || uses.repairs.is_some() {
            return;
        }
        self.draft.problem.clear();
        if let Some(function) = uses.function.take() {
            self.asked = None;
            self.dialog = Scroll::default();
            let device = uses.acts.and_then(|key| self.device(key));
            let place = device.and_then(|device| device.place_of(&function));
            self.focus = place.map(Action::UseOutput);
        } else if let Some(key) = uses.acts.take() {
            self.dialog = take(&mut uses.list);
            self.focus = Some(Action::UseDevice(key));
        }
    }

    /// Asks once more, because a device lost it.
    pub(crate) fn ask_repair(&mut self, number: u32) {
        let Some(info) = self.introductions.get(&number) else {
            return;
        };
        if info.state != IntroductionState::Lost {
            return;
        }
        let introduction = info.introduction.clone();
        self.draft = Draft::default();
        self.draft.name.set(&introduction.name);
        self.draft.uses = Choice {
            asks: Some(introduction.asks),
            acts: Some(introduction.acts),
            function: Some(introduction.function.clone()),
            repairs: Some(introduction),
            ..Choice::default()
        };
        self.ask(Question::Use);
        self.draft.problem = self.wished().err().unwrap_or_default();
    }

    /// A person agreed to exactly what the dialog says.
    pub(crate) fn introduce(&mut self) {
        if self.draft.saving.is_some() {
            return;
        }
        match self.wished() {
            Ok(introduction) => {
                self.draft.problem.clear();
                // The page that is open says what became of it.
                let id = self.wait_for(self.selected.unwrap_or(introduction.asks));
                self.draft.saving = Some(id);
                self.effects
                    .push(DevicesRequest::Introduce { id, introduction });
            }
            Err(problem) => {
                self.draft.problem = problem;
                self.dialog = Scroll::default();
            }
        }
    }

    /// What was chosen, or why that is not possible any more.
    fn wished(&self) -> Result<Introduction, String> {
        let uses = &self.draft.uses;
        let find = |key: Option<PublicKey>| {
            let device = key.and_then(|key| self.device(key));
            device.ok_or_else(|| explain(&DeviceProblem::UnknownDevice))
        };
        let (asks, acts) = (find(uses.asks)?, find(uses.acts)?);
        let repairs = uses.repairs.as_ref();
        for (device, side) in [(asks, Side::Asks), (acts, Side::Acts)] {
            if let Some(obstacle) = self.obstacle(device, side, repairs) {
                return Err(obstacle.advice(&device.info.name));
            }
        }
        let function = uses.function.clone().unwrap_or_default();
        if acts.place_of(&function).is_none() {
            let name = Some(acts.info.name.as_str());
            return Err(why_not(name, &DeviceProblem::UnknownFunction));
        }
        if let Some(introduction) = repairs {
            return Ok(introduction.clone());
        }
        let asks_name = asks.info.name.as_str();
        let state = self.state_of_use(asks.info.key, acts.info.key, &function);
        if let Some(problem) = state.and_then(|state| chosen_before(asks_name, state).1) {
            return Err(problem);
        }
        let name = String::from(self.draft.name.text().trim());
        if !is_name(&name) {
            return Err(NAME_RULE.into());
        }
        if !self.is_free(asks, &name) {
            return Err(why_not(Some(asks_name), &DeviceProblem::NameTaken));
        }
        Ok(Introduction {
            asks: asks.info.key,
            name,
            acts: acts.info.key,
            function,
        })
    }

    pub(crate) fn ask_end_use(&mut self, number: u32) {
        let info = self.introductions.get(&number);
        let info = info.filter(|one| can_end(one.state));
        if let Some(introduction) = info.map(|one| one.introduction.clone()) {
            self.draft = Draft::default();
            self.draft.uses.ends = Some(introduction);
            self.ask(Question::EndUse);
        }
    }

    pub(crate) fn end_use(&mut self) {
        let ends = self.draft.uses.ends.take();
        self.close_dialog();
        if let (Some(introduction), Some(page)) = (ends, self.selected) {
            let id = self.wait_for(page);
            self.effects
                .push(DevicesRequest::EndIntroduction { id, introduction });
        }
    }
}

impl Device {
    /// Also those that nobody has accepted yet.
    fn has_outputs(&self) -> bool {
        let new = self.changed.iter().flatten();
        let mut all = self.functions.iter().map(|one| &one.function).chain(new);
        all.any(is_output)
    }

    /// Of an output with this name.
    pub(crate) fn place_of(&self, name: &str) -> Option<usize> {
        let mut functions = self.functions.iter();
        functions.position(|one| is_output(&one.function) && one.function.name == name)
    }

    fn harm_of(&self, output: &str) -> Harm {
        let place = self.place_of(output);
        place.map_or(Harm::Unknown, |place| self.functions[place].said.harm)
    }
}

/// Also whether the service takes no other one for the same output.
const fn can_end(state: IntroductionState) -> bool {
    !matches!(state, IntroductionState::Ending { .. })
}
