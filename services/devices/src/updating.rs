//! Which device gets new firmware, and when. The files come from the stick. One
//! device at a time gets one, so a firmware that fails does not reach the
//! others: docs/adr/0055-firmware-from-evolos.md

use alloc::{rc::Rc, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::{Firmware, LastUpdate, Offer, PublicKey, Right, package};
use evolos_protocol::{
    DeviceListRequest, DeviceProblem, DevicesEvent, Update, UpdateWait, Updates,
};
use evolos_secure::{Publisher, is_signed};
use sha2::{Digest, Sha256};

use crate::{
    device::{Device, updating::Image},
    devices::{Devices, Output},
    saved::SavedUpdates,
};

/// A device gives up a new firmware after five minutes, and then it needs a
/// moment for the old one.
const AWAY: Duration = Duration::from_secs(10 * 60);
/// Without any progress for so long, the next device gets its turn.
const STILL: Duration = Duration::from_secs(10 * 60);
/// All of it has to be there after this time, or a device could hold up the
/// others with one byte after the other.
const LONGEST: Duration = Duration::from_secs(60 * 60);
/// An answer that comes so soon can still be from before the restart.
const RESTART: Duration = Duration::from_secs(10);
/// So long a new firmware has to run on one device before others get it by
/// themselves.
const PROVEN_SECONDS: u32 = 60 * 60;
/// How often such a device is asked how long it runs.
const ASK: Duration = Duration::from_secs(5 * 60);
/// Failed versions to remember, the newest ones.
const MOST_BAD: usize = 8;

/// The file for one kind of chip.
struct File {
    chip: String,
    state: FileState,
    /// Whether it runs on a device already, and long enough on one of them.
    is_used: bool,
    is_proven: bool,
}

enum FileState {
    Wanted,
    Missing,
    /// Its version, and how long the file is.
    Found(String, u32),
}

/// The device whose turn it is.
struct Turn {
    device: PublicKey,
    chip: String,
    version: String,
    stage: Stage,
    began: Duration,
    /// The bytes that this stage has at most so far, and since when.
    reached: (u32, Duration),
}

impl Turn {
    /// Whether it takes too long until the device has everything.
    fn is_late(&mut self, bytes: u32, now: Duration) -> bool {
        if bytes > self.reached.0 {
            self.reached = (bytes, now);
        }
        now >= self.end()
    }

    fn end(&self) -> Duration {
        (self.reached.1 + STILL).min(self.began + LONGEST)
    }
}

enum Stage {
    /// The file comes from the stick. So much is there.
    Reading(Vec<u8>),
    Sending,
    /// It starts with the new firmware, since then.
    Trial(Duration),
}

#[derive(Default)]
pub struct Updating {
    files: Vec<File>,
    /// What the storage was asked for, the chip and the first byte.
    asked: Option<(String, u32)>,
    turn: Option<Turn>,
    /// Versions that did not work, with their chip.
    bad: Vec<(String, String)>,
    /// Survives a restart of EvolOS: this device tries this version.
    trying: Option<(PublicKey, String)>,
    ask_at: Duration,
}

impl Updating {
    pub fn from_saved(saved: SavedUpdates) -> Updating {
        Updating {
            bad: saved.bad,
            trying: saved.trying,
            ..Updating::default()
        }
    }

    pub fn to_saved(&self, devices: &[Device]) -> SavedUpdates {
        let chosen = devices.iter().map(|device| (device.key, device.updates));
        SavedUpdates {
            chosen: chosen
                .filter(|(_, updates)| *updates != Updates::default())
                .collect(),
            bad: self.bad.clone(),
            trying: self.trying.clone(),
        }
    }

    /// The files belong to this EvolOS, and everything else to the list.
    pub fn take_files(&mut self, old: &mut Updating) {
        self.files = core::mem::take(&mut old.files);
        self.asked = old.asked.take();
    }

    pub fn has_turn(&self, device: PublicKey) -> bool {
        self.turn.as_ref().is_some_and(|turn| turn.device == device)
    }

    /// The storage has started again and knows of no question.
    pub fn storage_connected(&mut self) {
        self.asked = None;
    }

    /// The next question for the storage.
    pub fn next_request(&mut self) -> Option<DeviceListRequest> {
        if self.asked.is_some() {
            return None;
        }
        let (chip, start) = match &self.turn {
            Some(Turn {
                stage: Stage::Reading(content),
                chip,
                ..
            }) => {
                let is_whole = |file: &File| {
                    file.chip == *chip
                        && matches!(file.state, FileState::Found(_, length)
                            if content.len() >= length as usize)
                };
                if self.files.iter().any(is_whole) {
                    return None;
                }
                (chip.clone(), content.len() as u32)
            }
            _ => {
                let mut files = self.files.iter();
                let file = files.find(|file| matches!(file.state, FileState::Wanted))?;
                (file.chip.clone(), 0)
            }
        };
        self.asked = Some((chip.clone(), start));
        Some(DeviceListRequest::Firmware { chip, start })
    }

    fn want(&mut self, chip: &str) {
        if !chip.is_empty() && self.files.iter().all(|file| file.chip != chip) {
            self.files.push(File {
                chip: chip.into(),
                state: FileState::Wanted,
                is_used: false,
                is_proven: false,
            });
        }
    }

    /// The version in the file for this chip, if it is newer than this one.
    fn newer(&self, chip: &str, than: &str) -> Option<&str> {
        let file = self.files.iter().find(|file| file.chip == chip)?;
        let FileState::Found(version, _) = &file.state else {
            return None;
        };
        (number(version)? > number(than)?).then_some(version)
    }

    fn is_bad(&self, chip: &str, version: &str) -> bool {
        let mut bad = self.bad.iter();
        bad.any(|(of, one)| of == chip && one == version)
    }

    fn fails(&mut self, chip: &str, version: &str) {
        if !self.is_bad(chip, version) {
            self.bad.push((chip.into(), version.into()));
            let more = self.bad.len().saturating_sub(MOST_BAD);
            self.bad.drain(..more);
        }
    }
}

impl Devices {
    /// A part of a file arrived. `length` is the one of the whole file.
    pub fn file_arrived(&mut self, chip: &str, start: u32, length: u32, data: &[u8]) {
        let updating = &mut self.updating;
        let is_wanted = |asked: &mut (String, u32)| asked.0 == chip && asked.1 == start;
        if updating.asked.take_if(is_wanted).is_none() {
            return;
        }
        let mut files = updating.files.iter_mut();
        let Some(file) = files.find(|file| file.chip == chip) else {
            return;
        };
        if matches!(file.state, FileState::Wanted) {
            file.state = match version(chip, length, data) {
                Some(version) => FileState::Found(version, length),
                None => FileState::Missing,
            };
            return;
        }
        let Some(turn) = updating.turn.as_mut().filter(|turn| turn.chip == chip) else {
            return;
        };
        let Stage::Reading(content) = &mut turn.stage else {
            return;
        };
        if content.len() != start as usize {
            // An earlier turn asked for it.
            return;
        }
        let is_same = matches!(&file.state, FileState::Found(_, known) if *known == length);
        if is_same && !data.is_empty() && content.len() + data.len() <= length as usize {
            content.extend(data);
        } else {
            // Somebody changed the stick, or it is gone.
            file.state = FileState::Wanted;
            self.end_turn(Err(DeviceProblem::BadFile));
        }
    }

    pub(crate) fn choose_updates(&mut self, key: PublicKey, updates: Updates) {
        let Some(device) = self.all.iter_mut().find(|device| device.key == key) else {
            return;
        };
        device.updates = updates;
        device.not_installed = None;
        if updates == Updates::Never {
            device.is_queued = false;
            let mut turn = self.updating.turn.iter();
            // What starts there already cannot be stopped any more.
            if turn.any(|turn| turn.device == key && !matches!(turn.stage, Stage::Trial(_))) {
                device.stop_sending();
                self.updating.turn = None;
            }
        }
    }

    /// A person wants the newest firmware on this device.
    pub(crate) fn ask_update(&mut self, key: PublicKey) -> Result<(), DeviceProblem> {
        let device = self.all.iter_mut().find(|device| device.key == key);
        let device = device.ok_or(DeviceProblem::UnknownDevice)?;
        if device.updates == Updates::Never {
            return Err(DeviceProblem::NeverUpdates);
        }
        if !device.rights.develop {
            return Err(DeviceProblem::Missing(Right::Develop));
        }
        if self
            .updating
            .turn
            .as_ref()
            .is_some_and(|turn| turn.device == key && !matches!(device.update, Update::Away { .. }))
        {
            return Ok(());
        }
        let version = device.runs().and_then(|runs| {
            let newer = self.updating.newer(device.chip(), runs.version);
            newer.map(String::from)
        });
        version.ok_or(DeviceProblem::NoUpdate)?;
        if !device.is_connected() {
            return Err(DeviceProblem::Unreachable);
        }
        device.not_installed = None;
        device.is_queued = true;
        Ok(())
    }

    /// Does the next step of all updates. `can_send` is false while no device can
    /// be reached.
    pub fn go_on_updating(&mut self, can_send: bool, now: Duration) -> Vec<Output> {
        let mut outputs = Vec::new();
        if self.is_passive() {
            // The active manager does all of it, also what began here.
            self.updating.turn = None;
        } else {
            let all = self.all.iter();
            let updating = &mut self.updating;
            all.filter(|device| device.updates != Updates::Never)
                .for_each(|device| updating.want(device.chip()));
            self.look_for_proof();
            self.look_at_turn(now, &mut outputs);
            if can_send && !self.is_fixed() {
                self.next_turn(now);
                self.ask_proof(now, &mut outputs);
            }
        }
        outputs.extend(self.show_updates(now));
        outputs
    }

    /// When [`Devices::go_on_updating`] has something to do at the latest.
    pub(crate) fn updating_deadline(&self) -> Option<Duration> {
        if self.is_passive() {
            return None;
        }
        let turn = self.updating.turn.as_ref();
        let turn = turn.and_then(|turn| match turn.stage {
            Stage::Trial(since) => (!self.is_away()).then_some(since + AWAY),
            Stage::Reading(_) | Stage::Sending => Some(turn.end()),
        });
        let is_waiting = |device: &Device| {
            matches!(
                device.update,
                Update::Ready {
                    waits: Some(UpdateWait::Proven),
                    ..
                }
            )
        };
        let proof = self.all.iter().any(is_waiting);
        turn.into_iter()
            .chain(proof.then_some(self.updating.ask_at))
            .min()
    }

    /// Whether a device gets new firmware or starts with it, also since before a restart of
    /// EvolOS. One that nobody reaches any more holds up nobody.
    pub(crate) fn is_installing(&self) -> bool {
        (self.updating.turn.is_some() || self.updating.trying.is_some()) && !self.is_away()
    }

    fn is_away(&self) -> bool {
        let mut all = self.all.iter();
        all.any(|device| matches!(device.update, Update::Away { .. }))
    }

    fn look_at_turn(&mut self, now: Duration, outputs: &mut Vec<Output>) {
        let publisher = self.publisher();
        if self.updating.turn.is_none()
            && let Some((device, version)) = self.updating.trying.clone()
        {
            let mut all = self.all.iter();
            let known = all.find(|one| one.key == device);
            self.updating.turn = Some(Turn {
                device,
                chip: known.map_or("", Device::chip).into(),
                version,
                stage: Stage::Trial(now),
                began: now,
                reached: (0, now),
            });
        }
        let Some(turn) = &mut self.updating.turn else {
            return;
        };
        let key = turn.device;
        let Some(device) = self.all.iter_mut().find(|device| device.key == key) else {
            // Somebody removed it.
            self.updating.turn = None;
            self.updating.trying = None;
            return;
        };
        match &mut turn.stage {
            Stage::Reading(content) => {
                let chip = device.chip();
                let mut files = self.updating.files.iter();
                let length = files.find_map(|file| match &file.state {
                    FileState::Found(_, length) if file.chip == chip => Some(*length),
                    _ => None,
                });
                let Some(length) = length else {
                    return self.end_turn(Err(DeviceProblem::BadFile));
                };
                let has = content.len() as u32;
                if has < length {
                    if turn.is_late(has, now) {
                        self.end_turn(Err(DeviceProblem::BadFile));
                    }
                    return;
                }
                let content = core::mem::take(content);
                let Some(image) = image(content, publisher.as_ref()) else {
                    return self.end_turn(Err(DeviceProblem::BadFile));
                };
                turn.stage = Stage::Sending;
                turn.reached = (0, now);
                outputs.extend(self.with(key, |device| device.send_firmware(Rc::new(image), now)));
            }
            Stage::Sending => match device.take_sent_firmware() {
                Some(Ok(())) => {
                    turn.stage = Stage::Trial(now);
                    self.updating.trying = Some((key, turn.version.clone()));
                    device.expect_restart();
                }
                Some(Err(problem)) => self.end_turn(Err(problem)),
                None if turn.is_late(device.sent_bytes(), now) => {
                    device.stop_sending();
                    self.end_turn(Err(DeviceProblem::Unreachable));
                }
                None => {}
            },
            Stage::Trial(since) => {
                let is_late = now >= *since + AWAY;
                device.is_awaited = !is_late;
                let Some(runs) = device.runs() else {
                    return;
                };
                if runs.version == turn.version {
                    return self.end_turn(Ok(()));
                }
                if runs.last == LastUpdate::WentBack {
                    let (chip, version) = (String::from(device.chip()), turn.version.clone());
                    self.updating.fails(&chip, &version);
                    return self.end_turn(Ok(()));
                }
                if now < *since + RESTART {
                    return device.expect_restart();
                }
                // It runs the old one as if nothing had happened.
                self.end_turn(Err(DeviceProblem::Unconfirmed));
            }
        }
    }

    /// The next device can come.
    fn end_turn(&mut self, result: Result<(), DeviceProblem>) {
        self.updating.trying = None;
        let Some(turn) = self.updating.turn.take() else {
            return;
        };
        let mut all = self.all.iter_mut();
        let Some(device) = all.find(|device| device.key == turn.device) else {
            return;
        };
        device.is_awaited = false;
        let is_running = device
            .runs()
            .is_some_and(|runs| runs.version == turn.version);
        if is_running {
            // It works here after all, whatever happened before.
            let chip = device.chip();
            let bad = &mut self.updating.bad;
            bad.retain(|(of, version)| of != chip || *version != turn.version);
        }
        device.not_installed = result.err().map(|problem| (turn.version, problem));
    }

    fn next_turn(&mut self, now: Duration) {
        let is_free = match &self.updating.turn {
            None => true,
            // A person can decide that the others need not wait any longer.
            Some(_) => self.is_away() && self.all.iter().any(|device| device.is_queued),
        };
        // A device that goes to another Wi-Fi must not start again meanwhile.
        if !is_free || self.moves.has_turn() {
            return;
        }
        // It would start again in the middle.
        let can_start = |device: &&Device| !self.introducing.is_running_on(device.key);
        let by_person = |device: &&Device| device.is_queued && device.is_connected();
        let mut all = self.all.iter().filter(can_start);
        let next = all.find(by_person).or_else(|| {
            if self.has_next_to_move() {
                // A person waits for that, and for this nobody does.
                return None;
            }
            let mut all = self.all.iter().filter(can_start);
            all.find(|device| {
                device.updates == Updates::Automatic && self.waits(device) == Some(None)
            })
        });
        let Some(next) = next else {
            return;
        };
        let version = next.runs().and_then(|runs| {
            let newer = self.updating.newer(next.chip(), runs.version);
            newer.map(String::from)
        });
        let (key, next_chip) = (next.key, String::from(next.chip()));
        if let Some(old) = &self.updating.turn {
            // Nobody knows what became of it there, so it is not tried by itself.
            let (chip, version) = (old.chip.clone(), old.version.clone());
            self.updating.fails(&chip, &version);
            self.end_turn(Err(DeviceProblem::Unconfirmed));
        }
        if let Some(device) = self.all.iter_mut().find(|device| device.key == key) {
            device.is_queued = false;
        }
        self.updating.turn = version.map(|version| Turn {
            device: key,
            chip: next_chip,
            version,
            stage: Stage::Reading(Vec::new()),
            began: now,
            reached: (0, now),
        });
        self.updating.ask_at = now;
    }

    /// What an update of this device waits for by itself. The outer `None` means
    /// that there is none.
    fn waits(&self, device: &Device) -> Option<Option<UpdateWait>> {
        let runs = device.runs()?;
        let chip = device.chip();
        let version = self.updating.newer(chip, runs.version)?;
        let did_fail = device
            .not_installed
            .as_ref()
            .is_some_and(|(failed, _)| failed == version);
        if did_fail || self.updating.is_bad(chip, version) {
            return Some(Some(UpdateWait::Person));
        }
        if !device.rights.develop {
            return Some(Some(UpdateWait::Allowed));
        }
        let mut files = self.updating.files.iter();
        let file = files.find(|file| file.chip == chip)?;
        if file.is_used && !file.is_proven {
            return Some(Some(UpdateWait::Proven));
        }
        if !device.is_connected() {
            return Some(Some(UpdateWait::Reached));
        }
        Some(device.waits_until_off())
    }

    fn look_for_proof(&mut self) {
        for file in &mut self.updating.files {
            (file.is_used, file.is_proven) = (false, false);
            let FileState::Found(version, _) = &file.state else {
                continue;
            };
            for device in self.all.iter().filter(|device| device.chip() == file.chip) {
                if let Some(runs) = device.runs().filter(|runs| runs.version == version) {
                    file.is_used = true;
                    file.is_proven |= runs.uptime_seconds >= PROVEN_SECONDS;
                }
            }
        }
    }

    /// Asks the devices with a new firmware whether it still runs.
    fn ask_proof(&mut self, now: Duration, outputs: &mut Vec<Output>) {
        if now < self.updating.ask_at {
            return;
        }
        let waiting = self.all.iter().filter(|device| {
            device.updates == Updates::Automatic
                && self.waits(device) == Some(Some(UpdateWait::Proven))
        });
        let wanted: Vec<(String, String)> = waiting
            .filter_map(|device| {
                let version = self.updating.newer(device.chip(), device.runs()?.version)?;
                Some((device.chip().into(), version.into()))
            })
            .collect();
        if wanted.is_empty() {
            return;
        }
        self.updating.ask_at = now + ASK;
        let has_it = |device: &&Device| {
            wanted.iter().any(|(chip, version)| {
                device.chip() == chip && device.runs().is_some_and(|runs| runs.version == *version)
            })
        };
        let keys: Vec<PublicKey> = self.all.iter().filter(has_it).map(|one| one.key).collect();
        for key in keys {
            outputs.extend(self.with(key, |device| device.ask_about(now)));
        }
    }

    /// Tells the chat what is different now.
    fn show_updates(&mut self, now: Duration) -> Vec<Output> {
        let new: Vec<Update> = self
            .all
            .iter()
            .map(|one| self.update_of(one, now))
            .collect();
        let mut events = Vec::new();
        for (device, update) in self.all.iter_mut().zip(new) {
            if device.update != update {
                device.update = update;
                events.extend(device.show());
            }
        }
        let events: Vec<DevicesEvent> = events;
        events.into_iter().map(Output::Chat).collect()
    }

    fn update_of(&self, device: &Device, now: Duration) -> Update {
        if self.is_passive() {
            return Update::Nothing;
        }
        if let Some(turn) = &self.updating.turn
            && turn.device == device.key
        {
            let version = turn.version.clone();
            return match turn.stage {
                Stage::Reading(_) => Update::Sending {
                    version,
                    percent: 0,
                },
                // In steps, because each one is told.
                Stage::Sending => Update::Sending {
                    version,
                    percent: device.sent_percent().unwrap_or(100) / 5 * 5,
                },
                Stage::Trial(since) if now >= since + AWAY => Update::Away { version },
                Stage::Trial(_) => Update::Starting { version },
            };
        }
        let newer = device.runs().and_then(|runs| {
            let version = self.updating.newer(device.chip(), runs.version)?;
            Some((String::from(version), runs.last))
        });
        let Some((version, last)) = newer.filter(|_| device.updates != Updates::Never) else {
            return Update::Nothing;
        };
        if device.is_queued {
            return Update::Queued { version };
        }
        if let Some((failed, problem)) = &device.not_installed
            && *failed == version
        {
            let problem = problem.clone();
            return Update::Failed { version, problem };
        }
        if last == LastUpdate::WentBack && self.updating.is_bad(device.chip(), &version) {
            return Update::WentBack { version };
        }
        let waits = self.waits(device).flatten();
        Update::Ready {
            version,
            // Before a person starts it, only this is good to know.
            waits: waits.filter(|waits| {
                device.updates == Updates::Automatic || *waits == UpdateWait::Person
            }),
        }
    }
}

/// The version in a file for this chip. `None` if it is none, or if its
/// publisher did not sign exactly this.
pub(crate) fn version(chip: &str, length: u32, data: &[u8]) -> Option<String> {
    let offer = package::read_head(data, length)?.offer;
    let mark = offer.signature.concat();
    let is_real = is_signed(
        &offer.firmware.signed_bytes(),
        mark.as_slice().try_into().ok()?,
        &offer.publisher.0,
    );
    let version = offer.firmware.version.as_str();
    // It is shown, and compared with others.
    number(version)?;
    (is_real && offer.firmware.chip == chip).then(|| version.into())
}

/// `None` if the file is damaged. The device checks all of it again. This
/// EvolOS vouches for what is on its own stick, so it signs it too.
pub(crate) fn image(mut file: Vec<u8>, publisher: Option<&Publisher>) -> Option<Image> {
    let package = package::read_head(&file, file.len() as u32)?;
    let content = file.split_off(package.start as usize);
    let hash: [u8; 32] = Sha256::digest(&content).into();
    if hash != package.offer.firmware.hash {
        return None;
    }
    let own = publisher.map(|publisher| sign(&package.offer.firmware, publisher));
    Some(Image {
        offers: own.into_iter().chain([package.offer]).collect(),
        content,
    })
}

fn sign(firmware: &Firmware, publisher: &Publisher) -> Offer {
    let mark = publisher.sign(&firmware.signed_bytes());
    let mut signature = [[0; 32]; 2];
    signature[0].copy_from_slice(&mark[..32]);
    signature[1].copy_from_slice(&mark[32..]);
    Offer {
        firmware: firmware.clone(),
        publisher: PublicKey(publisher.public()),
        signature,
    }
}

pub use evolos_protocol::firmware_number as number;
