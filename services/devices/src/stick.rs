//! Keeps three files on the stick the same as what is here: the list, who runs
//! Automation, and what this computer keeps about its unit for itself. The storage
//! writes them and does not read them.

use alloc::vec::Vec;
use evolos_protocol::{
    DeviceListRequest, MAX_TEXT, MOST_VISITS, NotKept, RemoteChoice, RemoteEnd, Saving, Visit,
};
use evolos_saved::{AUTOMATE, DEVICES, Layout, UNIT};
use evolos_unit::{Follower, Part, Unreadable};

use crate::{devices::Devices, saved::SavedList, unit_file::UnitFile};

pub struct OnStick {
    list: Kept,
    /// The devices here come from a stick already.
    is_loaded: bool,
    may_differ: bool,
    automation: Kept,
    /// The same as `is_loaded`, for what Automation has to remember.
    is_automation_loaded: bool,
    unit: OfUnit,
    /// `Seat::changes` when it was compared last. `None` if it has to be.
    compared: Option<u32>,
    /// Somebody wants to know when the stick has this one of `Seat::changes`.
    pub waits_for: Option<u32>,
    /// The newest one that the storage was asked for, and that it has confirmed.
    asked: Option<u32>,
    confirmed: Option<u32>,
    /// As the storage said last.
    cannot_keep: bool,
}

impl Default for OnStick {
    fn default() -> Self {
        OnStick {
            list: Kept::new(DEVICES),
            is_loaded: false,
            may_differ: false,
            automation: Kept::new(AUTOMATE),
            is_automation_loaded: false,
            unit: OfUnit::default(),
            compared: None,
            waits_for: None,
            asked: None,
            confirmed: None,
            cannot_keep: false,
        }
    }
}

impl OnStick {
    /// A new storage says first what is on the stick.
    pub fn storage_connected(&mut self) {
        self.list.forget();
        self.automation.forget();
        (self.asked, self.confirmed) = (None, None);
        self.unit.file.forget();
    }

    /// Takes a part of the list from the stick. Returns whether these are new
    /// devices.
    pub fn receive(
        &mut self,
        data: &[u8],
        last: bool,
        devices: &mut Devices,
    ) -> Result<bool, Unreadable> {
        let Some(list) = self.list.add(data, last)? else {
            return Ok(false);
        };
        if self.is_loaded {
            // Only the storage has started again, so the list here is newer.
            SavedList::read(&list)?;
            self.list.content = Some(list);
            self.may_differ = true;
            return Ok(false);
        }
        devices.load(&list)?;
        self.is_loaded = true;
        self.list.content = Some(devices.save());
        Ok(true)
    }

    /// Takes a part of what the stick has for Automation, and gives all of it to
    /// the seat of the devices. Returns whether the seat has it now for the first
    /// time. False: more of it follows, or only the storage has started again.
    ///
    /// Unreadable as well if the list could not be read: without the unit, nobody
    /// knows whether a name in it still counts. Then the stick keeps what it has,
    /// and the seat learns that nothing can be saved.
    pub fn receive_automation(
        &mut self,
        data: &[u8],
        last: bool,
        devices: &mut Devices,
    ) -> Result<bool, Unreadable> {
        let is_new = match self.automation.add(data, last) {
            Ok(None) => return Ok(false),
            Ok(Some(all)) => self.load_automation(&all, devices),
            Err(error) => Err(error),
        };
        self.set_cannot_keep(is_new.is_err(), devices);
        is_new
    }

    fn load_automation(&mut self, data: &[u8], devices: &mut Devices) -> Result<bool, Unreadable> {
        if !self.is_loaded {
            return Err(Unreadable);
        }
        let saved = Follower::read(data)?;
        let is_new = !self.is_automation_loaded;
        if is_new {
            devices.seat_mut().load_follower(data)?;
            self.is_automation_loaded = true;
        }
        // The seat can have another one: a newer one, or one without a name that
        // does not count any more.
        self.automation.content = Some(saved.write());
        self.compared = None;
        Ok(is_new)
    }

    /// What became of the last [`DeviceListRequest::SaveAutomation`]. Tells the
    /// seat whether it can be saved. What could not be read stays on the stick, so
    /// after that, `Done` changes nothing. After `Fails`, nothing is sent again: the
    /// storage has the content and tries for as long as the stick is there.
    pub fn automation_saved(&mut self, saving: Saving, devices: &mut Devices) {
        let cannot_keep = saving == Saving::Fails || self.automation.content.is_none();
        self.set_cannot_keep(cannot_keep, devices);
    }

    fn set_cannot_keep(&mut self, cannot_keep: bool, devices: &mut Devices) {
        self.cannot_keep = cannot_keep;
        if cannot_keep {
            // It may be another stick next time.
            (self.asked, self.confirmed) = (None, None);
        }
        devices.seat_mut().set_cannot_keep(cannot_keep);
    }

    /// The answer to a [`DeviceListRequest::ConfirmAutomation`].
    pub fn automation_confirmed(&mut self, number: u32) {
        if Some(number) <= self.asked {
            self.confirmed = self.confirmed.max(Some(number));
        }
    }

    /// Up to which one of `Seat::changes` the stick has what Automation has to remember,
    /// if anybody knows. An error if the stick takes nothing.
    pub fn has(&self) -> Result<Option<u32>, NotKept> {
        match self.cannot_keep {
            true => Err(NotKept::Stick),
            false => Ok(self.confirmed),
        }
    }

    /// The list may be different from what is on the stick. Automation needs no
    /// such call, because `Seat::changes` says it.
    pub fn changed(&mut self) {
        self.may_differ = true;
    }

    /// The next message to the storage, so that a long list never has to wait
    /// in a channel. A list is sent to its end before the next one begins. After
    /// it comes Automation, and then what is kept about the unit.
    pub fn next_request(&mut self, devices: &Devices) -> Option<DeviceListRequest> {
        if self.list.can_change() && core::mem::take(&mut self.may_differ) {
            self.list.change(devices.save());
        }
        if let Some((data, last)) = self.list.next_part() {
            return Some(DeviceListRequest::Save { data, last });
        }
        let changes = Some(devices.seat().changes());
        if self.automation.can_change()
            && self.compared != changes
            && let Some(follower) = devices.seat().follower()
        {
            self.compared = changes;
            self.automation.change(follower.write());
        }
        if let Some((data, last)) = self.automation.next_part() {
            return Some(DeviceListRequest::SaveAutomation { data, last });
        }
        if let Some(question) = self.next_question(changes) {
            return Some(question);
        }
        let (data, last) = self.unit.next_part()?;
        Some(DeviceListRequest::SaveUnit { data, last })
    }

    /// Asks whether the stick has the newest one, if somebody waits for it. The storage
    /// has it already, or got it right before this.
    fn next_question(&mut self, changes: Option<u32>) -> Option<DeviceListRequest> {
        let is_known = self.automation.content.is_some() && self.compared == changes;
        let is_new = self.asked < self.waits_for;
        if !(is_known && is_new) {
            return None;
        }
        self.asked = changes;
        changes.map(DeviceListRequest::ConfirmAutomation)
    }
}

/// The third file: what this computer keeps about its unit for itself.
struct OfUnit {
    file: Kept,
    /// The unit of this EvolOS. `None` until the list was read.
    id: Option<Option<[u8; 16]>>,
    /// Somebody has left or joined a unit since the start, so nothing counts that
    /// was in the file then.
    has_moved: bool,
    /// The same as `OnStick::is_loaded`.
    is_loaded: bool,
    has_said: bool,
    /// The stick takes nothing, as far as the storage knows.
    is_failing: bool,
    /// What was in the file at the start, whichever unit it belongs to.
    found: Option<UnitFile>,
    /// What a person has chosen since then.
    chosen: Option<RemoteChoice>,
    /// Who has been here since then, the newest one first.
    visited: Vec<Visit>,
    may_differ: bool,
}

impl Default for OfUnit {
    fn default() -> Self {
        OfUnit {
            file: Kept::new(UNIT),
            id: None,
            has_moved: false,
            is_loaded: false,
            has_said: false,
            is_failing: false,
            found: None,
            chosen: None,
            visited: Vec::new(),
            may_differ: false,
        }
    }
}

impl OfUnit {
    /// What was found for this unit.
    fn known(&self, unit: [u8; 16]) -> Option<&UnitFile> {
        self.found.as_ref().filter(|found| found.unit == unit)
    }

    /// What has to be in the file, nothing if there is nothing to keep. `None` if it
    /// stays as it is.
    fn wanted(&self) -> Option<Vec<u8>> {
        let Some(unit) = self.id? else {
            return self.has_moved.then(Vec::new);
        };
        let known = self.known(unit);
        if self.chosen.is_none() && self.visited.is_empty() {
            return known.is_none().then(Vec::new);
        }
        let mut file = known.cloned().unwrap_or_else(|| UnitFile::new(unit));
        if let Some(choice) = self.chosen {
            file.choose(choice);
        }
        if !self.visited.is_empty() {
            file.set_visits(&self.visits(unit));
        }
        Some(file.write())
    }

    /// The newest one first.
    fn visits(&self, unit: [u8; 16]) -> Vec<Visit> {
        let mut all = self.visited.clone();
        all.extend(self.known(unit).map(UnitFile::visits).unwrap_or_default());
        all.truncate(MOST_VISITS);
        all
    }

    fn receive(&mut self, data: &[u8], last: bool) -> Result<bool, Unreadable> {
        let Some(all) = self.file.add(data, last)? else {
            return Ok(false);
        };
        let found = UnitFile::read(&all)?;
        self.file.content = Some(all);
        (self.is_failing, self.may_differ) = (false, true);
        // If only the storage has started again, what is here is newer.
        let is_new = !core::mem::replace(&mut self.is_loaded, true);
        if is_new && !self.has_moved {
            self.found = found;
        }
        Ok(is_new)
    }

    fn next_part(&mut self) -> Option<(Vec<u8>, bool)> {
        if self.file.can_change()
            && core::mem::take(&mut self.may_differ)
            && let Some(wanted) = self.wanted()
        {
            self.file.change(wanted);
        }
        self.file.next_part()
    }
}

impl OnStick {
    /// The unit to which this EvolOS belongs, or that there is none. Only after the
    /// list was read, and again after each change. The same one again does nothing.
    ///
    /// The first call says to which unit the file has to belong. If it belongs to
    /// another one, nothing in it counts. Without a unit it stays as it is: a newer
    /// EvolOS can have written it for a computer that is only operated. Each later
    /// call with another unit means that somebody left or joined, and then
    /// everything in the file is gone. So whoever joins again is asked again.
    pub fn set_unit(&mut self, id: Option<[u8; 16]>) {
        let before = self.unit.id.replace(id);
        if before == Some(id) {
            return;
        }
        if before.is_some() {
            self.unit.has_moved = true;
            (self.unit.found, self.unit.chosen) = (None, None);
            self.unit.visited.clear();
        }
        self.unit.may_differ = true;
    }

    /// Takes a part of what the stick has. Returns whether all of it is here for the
    /// first time. False: more of it follows, or only the storage has started
    /// again. After an error, the file stays as it is, and the choice is never.
    pub fn receive_unit(&mut self, data: &[u8], last: bool) -> Result<bool, Unreadable> {
        let is_new = self.unit.receive(data, last);
        self.unit.has_said |= last || is_new.is_err();
        is_new
    }

    /// What became of the last [`DeviceListRequest::SaveUnit`]. `Fails` comes also
    /// without one, if there is no such file.
    pub fn unit_saved(&mut self, saving: Saving) {
        self.unit.is_failing = saving == Saving::Fails;
        self.unit.has_said |= self.unit.is_failing;
    }

    /// Whether the stick has said what it has, also if that is nothing or cannot be
    /// read. Before that, [`OnStick::choice`] can be `None` although a person has
    /// chosen, so nobody may be asked yet.
    pub fn knows_choice(&self) -> bool {
        self.unit.has_said
    }

    /// Whether a new choice survives a restart. False until the stick has said what
    /// it has, if that cannot be read, and while the stick takes nothing.
    pub fn can_save_unit(&self) -> bool {
        self.unit.file.content.is_some() && !self.unit.is_failing
    }

    /// What a person chose for this unit. `None` means never, and that nobody was
    /// asked yet.
    pub fn choice(&self) -> Option<RemoteChoice> {
        let unit = self.unit.id.flatten()?;
        let found = || self.unit.known(unit).and_then(UnitFile::choice);
        self.unit.chosen.or_else(found)
    }

    /// A person chose it for this unit. [`OnStick::next_request`] saves it. Counts
    /// until the next start also if it cannot be saved, and wins over what the stick
    /// says later. Without a unit, nothing happens.
    pub fn choose(&mut self, choice: RemoteChoice) {
        if let Some(Some(_)) = self.unit.id {
            self.unit.chosen = Some(choice);
            self.unit.may_differ = true;
        }
    }

    /// Who was at this computer, the newest one first. Only for this unit.
    pub fn visits(&self) -> Vec<Visit> {
        let unit = self.unit.id.flatten();
        unit.map(|unit| self.unit.visits(unit)).unwrap_or_default()
    }

    /// Somebody is here now. [`OnStick::next_request`] saves it, so it stays also if the
    /// power goes.
    pub fn visit_began(&mut self, visit: Visit) {
        if let Some(Some(_)) = self.unit.id {
            self.unit.visited.insert(0, visit);
            self.unit.visited.truncate(MOST_VISITS);
            self.unit.may_differ = true;
        }
    }

    /// The last one is over.
    pub fn visit_ended(&mut self, seconds: u32, end: RemoteEnd) {
        let last = self.unit.visited.first_mut();
        if let Some(visit) = last.filter(|visit| visit.seconds.is_none()) {
            (visit.seconds, visit.end) = (Some(seconds), Some(end));
            self.unit.may_differ = true;
        }
    }
}

/// One of the files. Only its bytes matter here.
struct Kept {
    /// Most bytes of it.
    most: usize,
    /// What is still arriving.
    parts: Vec<u8>,
    /// What the storage has or is getting. `None` until it has said what is on
    /// the stick, and forever if that cannot be read. Then nothing is saved.
    content: Option<Vec<u8>>,
    /// How much of it was sent. `None` if there is nothing to send.
    sent: Option<usize>,
}

impl Kept {
    fn new(layout: Layout) -> Self {
        Kept {
            most: layout.most,
            parts: Vec::new(),
            content: None,
            sent: None,
        }
    }

    fn forget(&mut self) {
        self.parts.clear();
        self.content = None;
        self.sent = None;
    }

    /// Takes a part from the stick. Returns all of it after the last one.
    fn add(&mut self, data: &[u8], last: bool) -> Result<Option<Vec<u8>>, Unreadable> {
        if self.parts.len() + data.len() > self.most {
            self.parts.clear();
            return Err(Unreadable);
        }
        self.parts.extend(data);
        Ok(last.then(|| core::mem::take(&mut self.parts)))
    }

    /// Whether another one can begin: what is on the stick was read, and nothing
    /// is half sent.
    fn can_change(&self) -> bool {
        self.content.is_some() && self.sent.is_none()
    }

    /// Sends it if it is another one.
    fn change(&mut self, new: Vec<u8>) {
        if self.content.as_ref() != Some(&new) {
            self.content = Some(new);
            self.sent = Some(0);
        }
    }

    /// The next part for the storage, and whether it is the last one.
    fn next_part(&mut self) -> Option<(Vec<u8>, bool)> {
        let (start, content) = (self.sent?, self.content.as_ref()?);
        let end = content.len().min(start + MAX_TEXT);
        let last = end == content.len();
        self.sent = (!last).then_some(end);
        Some((content[start..end].into(), last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::slice::from_ref;
    use evolos_device::PublicKey;
    use evolos_protocol::{Choice, What};

    const KITCHEN: PublicKey = PublicKey([2; 32]);
    const ATTIC: PublicKey = PublicKey([3; 32]);

    /// The active manager of a unit of three, with a stick that has its list.
    fn pc() -> (OnStick, Devices) {
        let mut devices = Devices::default();
        devices.set_private_key([5; 32]);
        devices.seat_mut().start("Home", Some([7; 16]));
        let members = &mut devices.seat_mut().own_unit().unwrap().members;
        assert!(members.add(KITCHEN, "Kitchen".into()) && members.add(ATTIC, "Attic".into()));
        started(&devices.save())
    }

    fn started(list: &[u8]) -> (OnStick, Devices) {
        let (mut stick, mut devices) = (OnStick::default(), Devices::default());
        for (index, part) in list.chunks(MAX_TEXT).enumerate() {
            let last = (index + 1) * MAX_TEXT >= list.len();
            assert_eq!(stick.receive(part, last, &mut devices), Ok(last));
        }
        (stick, devices)
    }

    /// Everything the storage is told now: the lists, and what is for Automation.
    fn saved(stick: &mut OnStick, devices: &Devices) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        let (mut lists, mut others) = (Vec::new(), Vec::new());
        let (mut list, mut other) = (Vec::new(), Vec::new());
        while let Some(request) = stick.next_request(devices) {
            let (data, last, whole, all) = match request {
                DeviceListRequest::Save { data, last } => (data, last, &mut list, &mut lists),
                DeviceListRequest::SaveAutomation { data, last } => {
                    (data, last, &mut other, &mut others)
                }
                DeviceListRequest::Firmware { .. }
                | DeviceListRequest::ConfirmAutomation(_)
                | DeviceListRequest::SaveUnit { .. } => {
                    panic!("nobody wants it")
                }
            };
            assert!(data.len() <= MAX_TEXT);
            whole.extend(data);
            if last {
                all.push(core::mem::take(whole));
            }
        }
        assert!(list.is_empty() && other.is_empty(), "sent to the end");
        (lists, others)
    }

    fn saved_automation(stick: &mut OnStick, devices: &Devices) -> Vec<Vec<u8>> {
        let (lists, others) = saved(stick, devices);
        assert_eq!(lists, [] as [Vec<u8>; 0], "the list stays as it is");
        others
    }

    fn on(name: Option<PublicKey>, number: u32, state: &[u8]) -> Vec<u8> {
        let state = [&[state.len() as u8], state].concat();
        match name {
            Some(key) => [&[1, 1], &key.0[..], &[number as u8], &state].concat(),
            None => [&[1, 0, number as u8][..], &state].concat(),
        }
    }

    /// Only while it can be saved, a person can take it back to this EvolOS from
    /// the one that runs it.
    fn can_keep(devices: &mut Devices) -> bool {
        let me = devices.seat().me().unwrap();
        let unit = devices.seat().show(|_| None).unwrap();
        let mine = unit.managers.iter().find(|one| one.key == me);
        mine.unwrap().can_run_automation
    }

    const NOTHING: [Vec<u8>; 0] = [];

    /// What device management relies on, however the file is written.
    #[test]
    fn a_choice_counts_only_for_the_unit_where_it_was_made() {
        let always = RemoteChoice::new(Choice::Always, Choice::Always);
        let mut stick = OnStick::default();
        stick.choose(always);
        assert_eq!(stick.choice(), None, "nobody knows the unit yet");
        stick.set_unit(None);
        stick.choose(always);
        assert_eq!(stick.choice(), None, "there is nothing to choose");
        for next in [Some([8; 16]), None] {
            stick.set_unit(Some([7; 16]));
            assert_eq!(stick.choice(), None);
            stick.choose(always);
            stick.set_unit(Some([7; 16]));
            assert_eq!(stick.choice(), Some(always));
            stick.set_unit(next);
            assert_eq!(stick.choice(), None, "left for {next:?}");
        }
    }

    #[test]
    fn nobody_is_asked_before_the_stick_has_said_what_it_has() {
        let mut stick = OnStick::default();
        stick.set_unit(Some([7; 16]));
        assert!(!stick.knows_choice());
        // Nothing is in a new file.
        assert_eq!(stick.receive_unit(&[], true), Ok(true));
        assert!(stick.knows_choice());
        // Only the storage has started again.
        assert_eq!(stick.receive_unit(&[], true), Ok(false));
        // There is no such file.
        let mut stick = OnStick::default();
        stick.unit_saved(Saving::Fails);
        assert!(stick.knows_choice() && !stick.can_save_unit());
    }

    const HOME: Option<[u8; 16]> = Some([7; 16]);
    const OFFICE: Option<[u8; 16]> = Some([8; 16]);
    /// Of a newer EvolOS, so this one cannot read them.
    const VISITS: &[u8] = &[2, 3, 9, 9, 9];

    fn visit(began: u64) -> Visit {
        Visit {
            began: Some(began),
            seconds: None,
            who: PublicKey([7; 32]),
            name: "Study".into(),
            what: What::See,
            end: None,
        }
    }

    /// What `UNIT.DAT` has for this unit, with these sections.
    fn unit_file(unit: Option<[u8; 16]>, sections: &[&[u8]]) -> Vec<u8> {
        let count = [sections.len() as u8];
        [&[1], &unit.unwrap()[..], &count, &sections.concat()].concat()
    }

    fn both(choice: Choice) -> RemoteChoice {
        RemoteChoice::new(choice, choice)
    }

    fn section(choice: Choice) -> [u8; 5] {
        [1, 3, choice as u8, choice as u8, 1]
    }

    /// The storage has just told what this file has.
    fn with_file(content: &[u8]) -> OnStick {
        let mut stick = OnStick::default();
        assert_eq!(stick.receive_unit(content, true), Ok(true));
        stick
    }

    /// Everything that goes into the file of the unit now, and nothing else.
    fn saved_unit(stick: &mut OnStick) -> Vec<Vec<u8>> {
        let (mut all, mut whole) = (Vec::new(), Vec::new());
        while let Some(request) = stick.next_request(&Devices::default()) {
            let DeviceListRequest::SaveUnit { data, last } = request else {
                panic!("{request:?}");
            };
            assert!(data.len() <= MAX_TEXT);
            whole.extend(data);
            if last {
                all.push(core::mem::take(&mut whole));
            }
        }
        assert!(whole.is_empty(), "sent to the end");
        all
    }

    #[test]
    fn a_choice_is_there_again_after_a_restart() {
        let mut stick = with_file(&[]);
        assert!(stick.can_save_unit());
        stick.set_unit(HOME);
        assert_eq!((stick.choice(), saved_unit(&mut stick)), (None, vec![]));
        for kind in [Choice::Always, Choice::Never] {
            let choice = both(kind);
            stick.choose(choice);
            let before = unit_file(HOME, &[&section(kind)]);
            assert_eq!(saved_unit(&mut stick), from_ref(&before));
            // The same once more is no change for the stick.
            stick.choose(choice);
            assert_eq!(saved_unit(&mut stick), NOTHING);

            // The unit is known before the file or after it, which comes in parts.
            for unit_is_first in [true, false] {
                let mut again = OnStick::default();
                if unit_is_first {
                    again.set_unit(HOME);
                }
                assert_eq!(again.receive_unit(&before[..9], false), Ok(false));
                assert!(!again.knows_choice() && !again.can_save_unit());
                assert_eq!(again.receive_unit(&before[9..], true), Ok(true));
                assert!(again.knows_choice() && again.can_save_unit());
                again.set_unit(HOME);
                assert_eq!(again.choice(), Some(choice));
                assert_eq!(saved_unit(&mut again), NOTHING);
            }
        }
    }

    #[test]
    fn what_a_newer_evolos_keeps_there_stays() {
        let odd = &[200, 0][..];
        let mut stick = with_file(&unit_file(HOME, &[VISITS, odd]));
        stick.set_unit(HOME);
        assert_eq!(stick.choice(), None, "it has no choice");
        assert_eq!(saved_unit(&mut stick), NOTHING);
        for _ in 0..5 {
            for kind in [Choice::Always, Choice::Ask] {
                stick.choose(both(kind));
                let expected = unit_file(HOME, &[VISITS, odd, &section(kind)]);
                assert_eq!(saved_unit(&mut stick), from_ref(&expected));
                stick = with_file(&expected);
                stick.set_unit(HOME);
            }
        }
    }

    #[test]
    fn the_file_of_another_unit_does_not_count() {
        let old = unit_file(OFFICE, &[&section(Choice::Always), VISITS]);
        for unit_is_first in [true, false] {
            let mut stick = OnStick::default();
            if unit_is_first {
                stick.set_unit(HOME);
            }
            stick.receive_unit(&old, true).unwrap();
            stick.set_unit(HOME);
            assert_eq!(stick.choice(), None);
            // Whoever joins the old one again must not find it.
            assert_eq!(saved_unit(&mut stick), [vec![]]);
            stick.choose(both(Choice::Always));
            let new = unit_file(HOME, &[&section(Choice::Always)]);
            assert_eq!(saved_unit(&mut stick), [new]);
        }
    }

    #[test]
    fn a_visit_is_saved_when_it_begins_and_when_it_ends() {
        let old = unit_file(HOME, &[&section(Choice::Always)]);
        let mut stick = with_file(&old);
        stick.set_unit(HOME);
        assert_eq!(saved_unit(&mut stick), NOTHING);
        stick.visit_began(visit(5));
        let [file] = &saved_unit(&mut stick)[..] else {
            panic!("it is saved once");
        };
        // The power goes now.
        let mut stick = with_file(file);
        stick.set_unit(HOME);
        assert_eq!(stick.visits(), [visit(5)]);
        assert!(stick.choice().is_some(), "the choice stays");
        // Nobody knows when that one ended, and this is not the end of it.
        stick.visit_ended(3, RemoteEnd::Closed);
        assert_eq!(stick.visits(), [visit(5)]);
        stick.visit_began(visit(6));
        stick.visit_ended(9, RemoteEnd::StoppedThere);
        let whole = Visit {
            seconds: Some(9),
            end: Some(RemoteEnd::StoppedThere),
            ..visit(6)
        };
        let all = [whole, visit(5)];
        assert_eq!(stick.visits(), all);
        let file = saved_unit(&mut stick).pop().unwrap();
        let mut stick = with_file(&file);
        stick.set_unit(HOME);
        assert_eq!(stick.visits(), all);
        // They belong to the unit.
        stick.set_unit(None);
        assert_eq!(stick.visits(), []);
        stick.set_unit(HOME);
        assert_eq!(stick.visits(), []);
    }

    /// The stick is slow, and somebody comes at once.
    #[test]
    fn a_visit_before_the_file_was_read_loses_no_other_one() {
        let mut old = UnitFile::new(HOME.unwrap());
        let before: Vec<Visit> = (0..MOST_VISITS as u64).rev().map(visit).collect();
        old.set_visits(&before);
        let mut stick = OnStick::default();
        stick.set_unit(HOME);
        stick.visit_began(visit(99));
        assert_eq!(saved_unit(&mut stick), NOTHING);
        assert_eq!(stick.receive_unit(&old.write(), true), Ok(true));
        let mut expected = Vec::from([visit(99)]);
        expected.extend_from_slice(&before[..MOST_VISITS - 1]);
        assert_eq!(stick.visits(), expected);
        let file = saved_unit(&mut stick).pop().unwrap();
        assert_eq!(UnitFile::read(&file).unwrap().unwrap().visits(), expected);
    }

    #[test]
    fn without_a_unit_the_file_stays_until_somebody_joins() {
        let old = unit_file(HOME, &[VISITS, &section(Choice::Always)]);
        let mut stick = with_file(&old);
        assert_eq!(saved_unit(&mut stick), NOTHING, "nobody knows the unit yet");
        stick.set_unit(None);
        assert_eq!((stick.choice(), saved_unit(&mut stick)), (None, vec![]));
        stick.set_unit(HOME);
        assert_eq!(stick.choice(), None, "whoever joins is asked again");
        assert_eq!(saved_unit(&mut stick), [vec![]]);
    }

    #[test]
    fn whoever_leaves_takes_everything_from_the_file() {
        for (next, is_read_first) in [(None, true), (OFFICE, true), (None, false), (OFFICE, false)]
        {
            let old = unit_file(HOME, &[&section(Choice::Always), VISITS]);
            let mut stick = OnStick::default();
            if is_read_first {
                stick.receive_unit(&old, true).unwrap();
            }
            stick.set_unit(HOME);
            stick.set_unit(next);
            if !is_read_first {
                assert_eq!(stick.receive_unit(&old, true), Ok(true));
            }
            assert_eq!(stick.choice(), None);
            assert_eq!(saved_unit(&mut stick), [vec![]]);
            stick.set_unit(HOME);
            assert_eq!((stick.choice(), saved_unit(&mut stick)), (None, vec![]));
        }
    }

    #[test]
    fn whoever_comes_back_before_the_file_was_read_is_asked_again() {
        let old = unit_file(HOME, &[&section(Choice::Always)]);
        let mut stick = OnStick::default();
        for unit in [HOME, None, HOME] {
            stick.set_unit(unit);
        }
        assert_eq!(stick.receive_unit(&old, true), Ok(true));
        assert_eq!(stick.choice(), None);
        assert_eq!(saved_unit(&mut stick), [vec![]]);
    }

    #[test]
    fn a_choice_that_came_before_the_file_wins() {
        let old = unit_file(HOME, &[&section(Choice::Always), VISITS]);
        let new = unit_file(HOME, &[&section(Choice::Never), VISITS]);
        let mut stick = OnStick::default();
        stick.set_unit(HOME);
        // The stick comes late.
        stick.unit_saved(Saving::Fails);
        stick.choose(both(Choice::Never));
        assert_eq!(saved_unit(&mut stick), NOTHING, "nothing was read yet");
        assert!(stick.knows_choice() && !stick.can_save_unit());
        assert_eq!(stick.receive_unit(&old, true), Ok(true));
        assert!(stick.can_save_unit());
        assert_eq!(stick.choice(), Some(both(Choice::Never)));
        assert_eq!(saved_unit(&mut stick), [new]);
    }

    #[test]
    fn a_new_storage_gets_the_newer_choice() {
        let old = unit_file(HOME, &[&section(Choice::Always), VISITS]);
        let new = unit_file(HOME, &[&section(Choice::Never), VISITS]);
        let mut stick = with_file(&old);
        stick.set_unit(HOME);
        stick.storage_connected();
        assert!(stick.knows_choice() && !stick.can_save_unit());
        assert_eq!(stick.receive_unit(&old, true), Ok(false));
        assert_eq!(saved_unit(&mut stick), NOTHING);

        stick.choose(both(Choice::Never));
        assert_eq!(saved_unit(&mut stick), from_ref(&new));
        // The storage ended before that was on the stick, and half of an answer
        // does not count.
        stick.storage_connected();
        assert_eq!(stick.receive_unit(&old[..5], false), Ok(false));
        stick.storage_connected();
        assert_eq!(stick.receive_unit(&old, true), Ok(false));
        assert_eq!(stick.choice(), Some(both(Choice::Never)));
        assert_eq!(saved_unit(&mut stick), from_ref(&new));
        stick.storage_connected();
        assert_eq!(stick.receive_unit(&new, true), Ok(false));
        assert_eq!(saved_unit(&mut stick), NOTHING);
        // It ends before it hears that somebody has left.
        stick.storage_connected();
        stick.set_unit(None);
        assert_eq!(stick.receive_unit(&new, true), Ok(false));
        assert_eq!(saved_unit(&mut stick), [vec![]]);
    }

    #[test]
    fn an_unreadable_file_of_the_unit_is_never_written_over() {
        let good = unit_file(HOME, &[&section(Choice::Always)]);
        let half = &good[..good.len() - 1];
        let newer = [&[2], &good[1..]].concat();
        for foreign in [half, &newer, &[0; UNIT.most + 1]] {
            let mut stick = OnStick::default();
            stick.set_unit(HOME);
            assert_eq!(stick.receive_unit(&foreign[..1], false), Ok(false));
            assert_eq!(stick.receive_unit(&foreign[1..], true), Err(Unreadable));
            assert!(stick.knows_choice() && !stick.can_save_unit());
            assert_eq!(stick.choice(), None);
            // It counts until the next start.
            stick.choose(both(Choice::Never));
            stick.unit_saved(Saving::Done);
            assert!(!stick.can_save_unit());
            assert_eq!(stick.choice(), Some(both(Choice::Never)));
            assert_eq!(saved_unit(&mut stick), NOTHING);
            stick.set_unit(None);
            assert_eq!(saved_unit(&mut stick), NOTHING);
        }
        // It could be read before, and now it cannot.
        let mut stick = with_file(&good);
        stick.set_unit(HOME);
        stick.storage_connected();
        assert_eq!(stick.receive_unit(&newer, true), Err(Unreadable));
        assert_eq!(
            (stick.choice(), stick.can_save_unit()),
            (Some(both(Choice::Always)), false)
        );
        stick.choose(both(Choice::Never));
        assert_eq!(saved_unit(&mut stick), NOTHING);
        // Another stick, or somebody has repaired it.
        stick.storage_connected();
        assert_eq!(stick.receive_unit(&good, true), Ok(false));
        let new = unit_file(HOME, &[&section(Choice::Never)]);
        assert_eq!(saved_unit(&mut stick), [new]);
    }

    #[test]
    fn the_stick_can_fail_for_a_while() {
        let mut stick = with_file(&[]);
        stick.set_unit(HOME);
        stick.choose(both(Choice::Always));
        assert_eq!(saved_unit(&mut stick).len(), 1);
        for (saving, can_save) in [(Saving::Fails, false), (Saving::Done, true)] {
            stick.unit_saved(saving);
            assert_eq!(stick.can_save_unit(), can_save);
            // The storage has it and tries for as long as it takes.
            assert_eq!(saved_unit(&mut stick), NOTHING);
        }
    }

    #[test]
    fn the_file_of_the_unit_goes_last_and_changes_no_other_one() {
        let (mut stick, mut devices) = pc();
        let before = devices.save();
        stick.receive_automation(&[], true, &mut devices).unwrap();
        // A newer EvolOS keeps a lot there.
        let long = [&[2, 0x88, 0x27][..], &[9; 5000]].concat();
        let old = unit_file(HOME, &[&section(Choice::Never), &long]);
        for (index, part) in old.chunks(MAX_TEXT).enumerate() {
            let last = (index + 1) * MAX_TEXT >= old.len();
            assert_eq!(stick.receive_unit(part, last), Ok(last));
        }
        stick.set_unit(HOME);
        stick.choose(both(Choice::Always));
        devices.seat_mut().keep(b"on".into());
        assert!(matches!(
            stick.next_request(&devices),
            Some(DeviceListRequest::SaveAutomation { last: true, .. })
        ));
        let first = stick.next_request(&devices);
        let Some(DeviceListRequest::SaveUnit {
            data: mut whole,
            last: false,
        }) = first
        else {
            panic!("it is long");
        };
        // Meanwhile, all three change.
        devices.seat_mut().remove(KITCHEN);
        devices.seat_mut().keep(b"off".into());
        stick.changed();
        stick.choose(both(Choice::Never));
        let mut kinds = Vec::new();
        let mut rest = Vec::new();
        while let Some(request) = stick.next_request(&devices) {
            match request {
                DeviceListRequest::Save { last: true, .. } => kinds.push("list"),
                DeviceListRequest::SaveAutomation { last: true, .. } => kinds.push("automation"),
                DeviceListRequest::SaveUnit { data, last } => {
                    let to = if kinds.len() < 3 {
                        &mut whole
                    } else {
                        &mut rest
                    };
                    to.extend(data);
                    if last {
                        kinds.push("unit");
                    }
                }
                _ => panic!("{request:?}"),
            }
        }
        assert_eq!(kinds, ["list", "automation", "unit", "unit"]);
        let expected = |kind| unit_file(HOME, &[&section(kind), &long]);
        assert!(whole == expected(Choice::Always) && rest == expected(Choice::Never));

        // The list says nothing about it, so an older EvolOS reads it as ever.
        let (mut stick, devices) = pc();
        stick.receive_unit(&[], true).unwrap();
        stick.set_unit(HOME);
        stick.choose(both(Choice::Always));
        assert_eq!(saved_unit(&mut stick).len(), 1);
        assert_eq!(devices.save(), before);
    }

    #[test]
    fn a_change_is_saved_and_comes_back() {
        let (mut stick, mut devices) = pc();
        devices.seat_mut().keep(b"early".into());
        assert_eq!(stick.next_request(&devices), None, "nothing was read yet");
        assert_eq!(stick.receive_automation(&[], true, &mut devices), Ok(true));
        assert_eq!(saved_automation(&mut stick, &devices), NOTHING, "a new one");

        assert!(devices.seat_mut().keep(b"on".into()));
        let expected = [on(None, 0, b"on")];
        assert_eq!(saved_automation(&mut stick, &devices), expected);
        assert!(!devices.seat_mut().keep(b"on".into()));
        assert_eq!(saved_automation(&mut stick, &devices), NOTHING);
        assert!(devices.seat_mut().run_on(KITCHEN));
        let expected = [on(Some(KITCHEN), 1, b"on")];
        assert_eq!(saved_automation(&mut stick, &devices), expected);
        // There and back again is no change for the stick.
        assert!(devices.seat_mut().keep(b"off".into()) && devices.seat_mut().keep(b"on".into()));
        assert_eq!(saved_automation(&mut stick, &devices), NOTHING);

        let (mut stick, mut again) = started(&devices.save());
        let (first, rest) = expected[0].split_at(5);
        assert_eq!(
            stick.receive_automation(first, false, &mut again),
            Ok(false)
        );
        assert_eq!(again.seat().follower(), None);
        assert_eq!(stick.receive_automation(rest, true, &mut again), Ok(true));
        assert_eq!(again.seat().follower(), devices.seat().follower());
        assert_eq!(again.seat().runs_on(), Some(KITCHEN));
        assert_eq!(saved_automation(&mut stick, &again), NOTHING);
    }

    #[test]
    fn the_list_never_changes_with_it() {
        let (mut stick, mut devices) = pc();
        let before = devices.save();
        stick.receive_automation(&[], true, &mut devices).unwrap();
        devices.seat_mut().keep(b"on".into());
        devices.seat_mut().run_on(KITCHEN);
        stick.changed();
        assert_eq!(saved_automation(&mut stick, &devices).len(), 1);
        assert_eq!(devices.save(), before, "an older EvolOS reads it too");
    }

    #[test]
    fn the_list_goes_first_and_the_longest_one_arrives_whole() {
        let (mut stick, mut devices) = pc();
        stick.receive_automation(&[], true, &mut devices).unwrap();
        let state = alloc::vec![7; Follower::MOST_STATE];
        assert!(devices.seat_mut().keep(state));
        let first = stick.next_request(&devices);
        let Some(DeviceListRequest::SaveAutomation { data, last: false }) = first else {
            panic!("it is long");
        };
        let long = devices.seat().follower().unwrap().write();
        // Meanwhile, both change.
        devices.seat_mut().run_on(KITCHEN);
        devices.seat_mut().remove(KITCHEN);
        stick.changed();
        let next = stick.next_request(&devices);
        assert!(matches!(
            next,
            Some(DeviceListRequest::Save { last: true, .. })
        ));
        let (lists, mut others) = saved(&mut stick, &devices);
        assert_eq!(lists, NOTHING);
        others[0].splice(0..0, data);
        assert!(others == [long, devices.seat().follower().unwrap().write()]);
    }

    #[test]
    fn a_new_storage_gets_what_is_newer_here() {
        let (mut stick, mut devices) = pc();
        let old = on(Some(KITCHEN), 1, b"on");
        assert_eq!(stick.receive_automation(&old, true, &mut devices), Ok(true));
        assert!(devices.seat_mut().run_on(ATTIC));
        assert_eq!(saved_automation(&mut stick, &devices).len(), 1);
        // The storage ended before that was on the stick.
        stick.storage_connected();
        assert!(devices.seat_mut().keep(b"off".into()));
        assert_eq!(stick.next_request(&devices), None);
        assert_eq!(
            stick.receive_automation(&old, true, &mut devices),
            Ok(false)
        );
        assert_eq!(devices.seat().runs_on(), Some(ATTIC));
        let expected = [on(Some(ATTIC), 2, b"off")];
        assert_eq!(saved_automation(&mut stick, &devices), expected);
        // The next one has it already, and half of an answer does not count.
        stick.storage_connected();
        assert_eq!(
            stick.receive_automation(b"half", false, &mut devices),
            Ok(false)
        );
        stick.storage_connected();
        let same = stick.receive_automation(&expected[0], true, &mut devices);
        assert_eq!(same, Ok(false));
        assert_eq!(saved_automation(&mut stick, &devices), NOTHING);
    }

    /// The power went after the list was saved and before the other file was.
    #[test]
    fn a_name_that_does_not_count_any_more_goes_from_the_stick() {
        let (_, mut devices) = pc();
        devices.seat_mut().remove(KITCHEN);
        let (mut stick, mut devices) = started(&devices.save());
        let old = on(Some(KITCHEN), 1, b"on");
        assert_eq!(stick.receive_automation(&old, true, &mut devices), Ok(true));
        assert_eq!(devices.seat().runs_on(), devices.seat().me());
        assert_eq!(saved_automation(&mut stick, &devices), [on(None, 2, b"on")]);
    }

    #[test]
    fn what_cannot_be_read_is_never_written_over() {
        for foreign in [&[2, 0, 0, 0][..], &[1], &[0; AUTOMATE.most + 1]] {
            let (mut stick, mut devices) = pc();
            let parts = [(&foreign[..1], false), (&foreign[1..], true)];
            let results =
                parts.map(|(part, last)| stick.receive_automation(part, last, &mut devices));
            assert_eq!(results, [Ok(false), Err(Unreadable)]);
            assert_eq!(devices.seat().follower(), None);
            assert!(!devices.seat_mut().run_on(KITCHEN));
            stick.automation_saved(Saving::Done, &mut devices);
            assert!(!can_keep(&mut devices));
            stick.changed();
            assert_eq!(saved(&mut stick, &devices), (vec![], vec![]));
            // Another stick, or somebody has repaired it.
            stick.storage_connected();
            let good = on(Some(KITCHEN), 1, b"on");
            assert_eq!(
                stick.receive_automation(&good, true, &mut devices),
                Ok(true)
            );
            assert!(can_keep(&mut devices));
        }
        // It could be read before, and now it cannot.
        let (mut stick, mut devices) = pc();
        let good = on(Some(KITCHEN), 1, b"on");
        stick.receive_automation(&good, true, &mut devices).unwrap();
        stick.storage_connected();
        let result = stick.receive_automation(&[2], true, &mut devices);
        assert_eq!(result, Err(Unreadable));
        assert!(!can_keep(&mut devices));
        assert!(devices.seat_mut().keep(b"off".into()));
        assert_eq!(saved_automation(&mut stick, &devices), NOTHING);
        assert_eq!(devices.seat().runs_on(), Some(KITCHEN), "it goes on");
    }

    #[test]
    fn without_the_list_it_does_not_count() {
        let (mut stick, mut devices) = (OnStick::default(), Devices::default());
        assert_eq!(stick.receive(&[200], true, &mut devices), Err(Unreadable));
        let good = on(Some(KITCHEN), 1, b"on");
        let result = stick.receive_automation(&good, true, &mut devices);
        assert_eq!(result, Err(Unreadable));
        assert_eq!(devices.seat().follower(), None);
        assert_eq!(saved(&mut stick, &devices), (vec![], vec![]));
    }

    #[test]
    fn the_seat_knows_whether_it_can_be_saved() {
        let (mut stick, mut devices) = pc();
        stick.automation_saved(Saving::Fails, &mut devices);
        assert!(!can_keep(&mut devices), "there is no stick");
        let away = on(Some(KITCHEN), 1, b"on");
        assert_eq!(
            stick.receive_automation(&away, true, &mut devices),
            Ok(true)
        );
        assert!(can_keep(&mut devices), "it came late");
        for (saving, expected) in [(Saving::Fails, false), (Saving::Done, true)] {
            stick.automation_saved(saving, &mut devices);
            assert_eq!(can_keep(&mut devices), expected);
        }
    }

    #[test]
    fn the_storage_is_asked_once_somebody_waits_and_only_a_new_answer_counts() {
        let (mut stick, mut devices) = pc();
        stick.receive_automation(&[], true, &mut devices).unwrap();
        devices.seat_mut().keep(b"on".into());
        let first = devices.seat().changes();
        assert_eq!(saved_automation(&mut stick, &devices).len(), 1);
        assert_eq!(stick.next_request(&devices), None, "nobody waits");
        stick.waits_for = Some(first);
        let question = Some(DeviceListRequest::ConfirmAutomation(first));
        assert_eq!(stick.next_request(&devices), question);
        assert_eq!(stick.next_request(&devices), None, "only once");
        stick.automation_saved(Saving::Done, &mut devices);
        assert_eq!(stick.has(), Ok(None), "that can be about an older one");
        stick.automation_confirmed(first + 1);
        assert_eq!(stick.has(), Ok(None), "nobody asked for that");
        stick.automation_confirmed(first);
        assert_eq!(stick.has(), Ok(Some(first)));

        // There and back is nothing to write, but the storage has to say so.
        devices.seat_mut().keep(b"off".into());
        devices.seat_mut().keep(b"on".into());
        let second = devices.seat().changes();
        stick.waits_for = Some(second);
        let question = Some(DeviceListRequest::ConfirmAutomation(second));
        assert_eq!(stick.next_request(&devices), question);
        // Then it fails, and works again later.
        stick.automation_saved(Saving::Fails, &mut devices);
        assert_eq!(stick.has(), Err(NotKept::Stick));
        stick.automation_saved(Saving::Done, &mut devices);
        assert_eq!(stick.has(), Ok(None));
        assert_eq!(stick.next_request(&devices), question);
        // The next storage knows nothing of that.
        stick.storage_connected();
        stick.automation_confirmed(second);
        assert_eq!(stick.has(), Ok(None));
        assert_eq!(
            stick.next_request(&devices),
            None,
            "it says first what it has"
        );
        let same = on(None, 0, b"on");
        stick.receive_automation(&same, true, &mut devices).unwrap();
        assert_eq!(stick.next_request(&devices), question);
    }

    /// The copy of the active manager can come before the own file was read.
    #[test]
    fn a_copy_that_came_first_is_newer() {
        let (_, mut devices) = pc();
        devices.seat_mut().lead(KITCHEN, 2, 0);
        let (mut stick, mut devices) = started(&devices.save());
        assert!(devices.seat().is_passive());
        let copy = on(Some(ATTIC), 4, b"new");
        devices.seat_mut().copy_follower(&copy, KITCHEN).unwrap();
        assert_eq!(stick.next_request(&devices), None);
        let old = on(None, 1, b"old");
        assert_eq!(stick.receive_automation(&old, true, &mut devices), Ok(true));
        assert_eq!(saved_automation(&mut stick, &devices), [copy]);
    }
}
