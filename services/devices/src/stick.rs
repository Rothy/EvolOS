//! Keeps three files on the stick the same as what is here: the list, who runs
//! Automation, and what this computer keeps about its unit for itself. The storage
//! writes them and does not read them.

use alloc::vec::Vec;
use evolos_protocol::{DeviceListRequest, MAX_TEXT, RemoteChoice, Saving};
use evolos_saved::{AUTOMATE, DEVICES, Layout};
use evolos_unit::{Follower, Part, Unreadable};

use crate::{devices::Devices, saved::SavedList};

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
        }
    }
}

impl OnStick {
    /// A new storage says first what is on the stick.
    pub fn storage_connected(&mut self) {
        self.list.forget();
        self.automation.forget();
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
        devices.seat_mut().set_cannot_keep(is_new.is_err());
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
        devices.seat_mut().set_cannot_keep(cannot_keep);
    }

    /// The list may be different from what is on the stick. Automation needs no
    /// such call, because `Seat::changes` says it.
    pub fn changed(&mut self) {
        self.may_differ = true;
    }

    /// The next message to the storage, so that a long list never has to wait
    /// in a channel. A list is sent to its end before the next one begins, and
    /// Automation comes after it.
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
        let (data, last) = self.automation.next_part()?;
        Some(DeviceListRequest::SaveAutomation { data, last })
    }
}

/// The third file. The file itself is not built yet: nothing is read or saved, so
/// a choice lasts only until the next start.
#[derive(Default)]
struct OfUnit {
    /// The unit of this EvolOS. `None` until the list was read.
    id: Option<Option<[u8; 16]>>,
    choice: Option<RemoteChoice>,
    has_said: bool,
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
        if self.unit.id.replace(id) != Some(id) {
            self.unit.choice = None;
        }
    }

    /// Takes a part of what the stick has. Returns whether all of it is here for the
    /// first time. False: more of it follows, or only the storage has started
    /// again. After an error, the file stays as it is, and the choice is never.
    pub fn receive_unit(&mut self, _data: &[u8], last: bool) -> Result<bool, Unreadable> {
        let is_new = last && !self.unit.has_said;
        self.unit.has_said |= last;
        Ok(is_new)
    }

    /// What became of the last [`DeviceListRequest::SaveUnit`]. `Fails` comes also
    /// without one, if there is no such file.
    pub fn unit_saved(&mut self, saving: Saving) {
        self.unit.has_said |= saving == Saving::Fails;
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
        false
    }

    /// What a person chose for this unit. `None` means never, and that nobody was
    /// asked yet.
    pub fn choice(&self) -> Option<RemoteChoice> {
        self.unit.choice
    }

    /// A person chose it for this unit. [`OnStick::next_request`] saves it. Counts
    /// until the next start also if it cannot be saved, and wins over what the stick
    /// says later. Without a unit, nothing happens.
    pub fn choose(&mut self, choice: RemoteChoice) {
        if let Some(Some(_)) = self.unit.id {
            self.unit.choice = Some(choice);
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
    use evolos_device::PublicKey;
    use evolos_protocol::Choice;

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
                DeviceListRequest::Firmware { .. } | DeviceListRequest::SaveUnit { .. } => {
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
