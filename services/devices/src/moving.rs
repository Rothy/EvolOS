//! Moves devices to another Wi-Fi over the network, one after the other, after a person
//! agreed to exactly these. The first one has to show that EvolOS reaches it there.
//! Nothing of this is saved, so no restart and no other manager goes on with it:
//! docs/adr/0077-another-wi-fi-for-a-group.md

use alloc::{collections::BTreeSet, vec::Vec};
use core::time::Duration;
use evolos_device::{NetworkProblem, PublicKey, Refusal};
use evolos_protocol::{
    DeviceProblem, DeviceWifiEvent, DeviceWifiRequest, DevicesEvent, MAX_DEVICES, MoveEnd,
    MoveState, MoveStep, Moving, WifiName,
};

use crate::{
    device::{
        Device,
        moving::{Judged, Login, Told},
    },
    devices::{Devices, Output, failed},
};

/// Until a device whose turn it is has a line and has said where it is. Others come then.
const MEET: Duration = Duration::from_secs(60);
/// For the answer of `keys`. It does nothing else while it opens its file.
const KEYS: Duration = Duration::from_secs(45);
/// A device that fails needs up to 189 seconds until it gives up, and then 63 more for the
/// old Wi-Fi, see `embedded/espressif/src/radio.rs`. This leaves some room.
const AWAY: Duration = Duration::from_secs(8 * 60);
/// Between two questions to a device that still tries.
const AGAIN: Duration = Duration::from_secs(5);
/// How often one device is told, if it never says why it stays.
const TRIES: u8 = 2;
/// With so many devices that nobody reaches any more, no other one is told.
const MOST_AWAY: usize = 2;

/// Everything about moves. Whom a person named and what became of them is in each
/// [`Device`].
#[derive(Default)]
pub struct Moves {
    /// The parts of a wish, until the last one is there.
    coming: Option<Coming>,
    /// The move that goes on, or the last one.
    last: Option<Move>,
    /// The device whose turn it is.
    turn: Option<Turn>,
    /// What the chat knows.
    shown: Option<Moving>,
    /// Something is to do at once.
    is_due: bool,
}

struct Coming {
    id: u32,
    network: WifiName,
    devices: Vec<PublicKey>,
}

struct Move {
    network: WifiName,
    /// How often a person agreed, because one more yes can add devices.
    yes: u32,
    /// Since the last yes, a device was told, and EvolOS reached it there.
    is_proven: bool,
    /// Those that were told, and then a person took care of them.
    taken: BTreeSet<[u8; 32]>,
    end: Option<MoveEnd>,
    /// How many were there and how many there were, once the list belongs to somebody else.
    counted: Option<(u16, u16)>,
}

struct Turn {
    device: PublicKey,
    network: WifiName,
    stage: Stage,
    /// The last yes when `keys` was asked for it.
    yes: u32,
    /// The move was not proven then.
    is_first: bool,
    /// The move is over. What becomes of the device still counts for the device.
    is_stopped: bool,
    tries: u8,
    /// The number of the question to `keys`. It means nothing to a new cell `keys`.
    number: Option<u32>,
}

/// In their order. The times say when it takes too long.
#[derive(Clone, Copy)]
enum Stage {
    /// Until the device has a line and said where it is.
    Meet(Duration),
    /// Until `keys` has answered.
    Ask(Duration),
    /// Until the device has the request.
    Tell,
    /// Until EvolOS knows what became of it. Then, when to ask it once more.
    Look(Duration, Option<Duration>),
}

impl Moves {
    fn is_running(&self) -> bool {
        self.last.as_ref().is_some_and(|last| last.end.is_none())
    }

    pub fn has_turn(&self) -> bool {
        self.turn.is_some()
    }

    pub fn is_on(&self, device: PublicKey) -> bool {
        self.turn.as_ref().is_some_and(|turn| turn.device == device)
    }

    /// How far it is.
    fn report(&self, devices: &[Device]) -> Option<Moving> {
        let last = self.last.as_ref()?;
        let (done, all) = last.counted.unwrap_or_else(|| {
            let all = devices.iter().filter(|device| device.wifi.is_named);
            let done = all.clone().filter(|device| device.is_in(&last.network));
            (done.count() as u16, all.count() as u16)
        });
        Some(Moving {
            network: last.network.clone(),
            done,
            all,
            step: match (last.end, &self.turn) {
                (Some(end), _) => MoveStep::Over(end),
                (None, Some(turn)) if turn.is_stopped => MoveStep::Before(turn.device),
                (None, Some(turn)) => MoveStep::At(turn.device),
                (None, None) => MoveStep::Waits,
            },
        })
    }
}

impl Devices {
    /// A part of a wish to move these devices. Only the last one gets an answer.
    pub(crate) fn ask_move(
        &mut self,
        id: u32,
        network: WifiName,
        devices: Vec<PublicKey>,
        is_last: bool,
    ) -> Vec<Output> {
        let coming = self.moves.coming.take();
        let mut coming = coming
            .filter(|coming| coming.id == id && coming.network == network)
            .unwrap_or(Coming {
                id,
                network,
                devices: Vec::new(),
            });
        let room = MAX_DEVICES.saturating_sub(coming.devices.len());
        coming.devices.extend(devices.into_iter().take(room));
        if !is_last {
            self.moves.coming = Some(coming);
            return Vec::new();
        }
        match self.begin_move(coming.network, &coming.devices) {
            Ok(()) => Vec::from([Output::Chat(DevicesEvent::Done { id })]),
            Err(problem) => failed(id, problem),
        }
    }

    fn begin_move(
        &mut self,
        network: WifiName,
        devices: &[PublicKey],
    ) -> Result<(), DeviceProblem> {
        let is_running = self.moves.is_running();
        let last = self.moves.last.as_ref();
        if is_running && last.is_some_and(|last| last.network != network) {
            return Err(DeviceProblem::OtherMove);
        }
        let devices: BTreeSet<[u8; 32]> = devices.iter().map(|key| key.0).collect();
        let (rules, folders) = (&self.wifi_rules, &self.folders);
        let is_meant = |device: &Device| {
            devices.contains(&device.key.0) && rules.wanted(folders, device) == Some(&network)
        };
        if !self.all.iter().any(is_meant) {
            return Err(DeviceProblem::NothingToMove);
        }
        for device in &mut self.all {
            let is_meant = is_meant(device);
            let is_here = device.is_in(&network);
            let wifi = &mut device.wifi;
            if !is_running {
                (wifi.is_named, wifi.can_return) = (false, false);
            }
            if is_meant {
                wifi.is_named = true;
                wifi.passes = 0;
                wifi.can_return = wifi.state == MoveState::Away && !is_here;
                match wifi.state {
                    // One that still tries because of an earlier wish is judged first.
                    MoveState::Tries => {}
                    // Nobody can tell it anything, and the page says what helps.
                    MoveState::Away if !is_here => {}
                    _ if is_here => wifi.state = MoveState::Still,
                    _ => wifi.state = MoveState::Waits,
                }
            }
        }
        if is_running {
            // What was proven can be long ago, and the password can be a new one.
            if let Some(last) = &mut self.moves.last {
                last.yes = last.yes.wrapping_add(1);
                last.is_proven = false;
            }
        } else {
            self.moves.last = Some(Move {
                network,
                yes: 0,
                is_proven: false,
                taken: BTreeSet::new(),
                end: None,
                counted: None,
            });
            let is_missing = |device: &&Device| waits(device) || device.wifi.can_return;
            let mut waiting = self.all.iter().filter(is_missing).peekable();
            let is_reached = waiting.peek().is_none() || waiting.any(Device::is_connected);
            if !is_reached && !self.moves.has_turn() {
                self.end_move(MoveEnd::Unreachable);
            }
        }
        self.moves.is_due = true;
        Ok(())
    }

    /// Nobody is told any more. A device that was told is still judged.
    fn end_move(&mut self, end: MoveEnd) {
        let Some(last) = self.moves.last.as_mut().filter(|last| last.end.is_none()) else {
            return;
        };
        last.end = Some(end);
        self.moves.is_due = true;
        if let Some(mut turn) = self.moves.turn.take() {
            let can_still_go = match turn.stage {
                Stage::Meet(_) | Stage::Ask(_) => false,
                Stage::Tell => self.find(turn.device).is_some_and(Device::stop_move),
                Stage::Look(..) => true,
            };
            if can_still_go {
                turn.is_stopped = true;
                self.moves.turn = Some(turn);
            } else {
                self.release(&turn);
            }
        }
        for device in self.all.iter_mut().filter(|device| waits(device)) {
            device.wifi.state = MoveState::Still;
        }
    }

    /// A person does not want it any more.
    pub(crate) fn stop_moving(&mut self) {
        self.moves.coming = None;
        self.end_move(MoveEnd::Stopped);
    }

    /// The devices belong to somebody else now, or will in a moment. Nobody here visits them
    /// any more, so nobody can say what became of the last one.
    pub(crate) fn give_up_moving(&mut self) {
        self.moves.coming = None;
        self.end_move(MoveEnd::Replaced);
        if let Some(turn) = self.moves.turn.take()
            && let Some(device) = self.find(turn.device)
        {
            device.stop_move();
            device.wifi.is_on_turn = false;
            device.wifi.state = MoveState::Still;
        }
    }

    /// The moves for the list that takes the place of this one.
    pub(crate) fn hand_over_moves(&mut self) -> Moves {
        self.give_up_moving();
        let report = self.moves.report(&self.all);
        let mut moves = core::mem::take(&mut self.moves);
        if let (Some(last), Some(report)) = (&mut moves.last, report) {
            last.counted = Some((report.done, report.all));
        }
        moves
    }

    /// A person takes care of this device: gives it a Wi-Fi over the cable or on its page, or
    /// removes it. That counts, whatever a move wants. If it was told, it is lost for the
    /// move, because nobody has seen it in the new Wi-Fi.
    pub(crate) fn decide_wifi(&mut self, key: PublicKey) {
        let turn = self.moves.turn.take_if(|turn| turn.device == key);
        self.moves.is_due |= turn.is_some();
        let Some(device) = self.find(key) else {
            return;
        };
        let can_still_go = device.stop_move();
        let wifi = &mut device.wifi;
        (wifi.is_on_turn, wifi.can_return) = (false, false);
        let was_away = wifi.is_named && wifi.state == MoveState::Away;
        if matches!(
            wifi.state,
            MoveState::Waits | MoveState::Tries | MoveState::Away
        ) {
            wifi.state = MoveState::Still;
        }
        let was_told = |turn: &Turn| {
            !turn.is_stopped && (can_still_go || matches!(turn.stage, Stage::Look(..)))
        };
        let turn = turn.filter(was_told);
        if (was_away || turn.is_some())
            && let Some(last) = &mut self.moves.last
        {
            last.taken.insert(key.0);
        }
        if let Some(turn) = turn {
            self.is_lost(&turn);
        }
    }

    /// Nobody reaches this device any more, or a person had to help it. This decides whether
    /// others follow.
    fn is_lost(&mut self, turn: &Turn) {
        if turn.is_first {
            self.end_move(MoveEnd::First(turn.device));
        } else if self.count_lost() >= MOST_AWAY {
            self.end_move(MoveEnd::Lost(turn.device));
        }
    }

    fn count_lost(&self) -> usize {
        let Some(last) = &self.moves.last else {
            return 0;
        };
        let mut lost = last.taken.clone();
        for device in &self.all {
            if device.is_in(&last.network) {
                lost.remove(&device.key.0);
            } else if device.wifi.is_named && device.wifi.state == MoveState::Away {
                lost.insert(device.key.0);
            }
        }
        lost.len()
    }

    /// The answer of the cell `keys`. One to another question than the open one means
    /// nothing, and its password goes.
    pub(crate) fn keys_answered(&mut self, event: DeviceWifiEvent, now: Duration) -> Vec<Output> {
        let (number, login) = match event {
            DeviceWifiEvent::Given { number, login } => (number, Some(login)),
            DeviceWifiEvent::NotGiven { number } => (number, None),
        };
        let is_open =
            |turn: &Turn| matches!(turn.stage, Stage::Ask(_)) && turn.number == Some(number);
        let network = self.moves.turn.as_ref().filter(|turn| is_open(turn));
        let network = network.map(|turn| turn.network.clone());
        // It is overwritten as soon as this goes, wherever this ends.
        let login = login.and_then(|login| {
            let nothing = WifiName(alloc::string::String::new());
            Login::new(login, network.as_ref().unwrap_or(&nothing))
        });
        if network.is_none() {
            return Vec::new();
        }
        let Some(login) = login else {
            self.end_move(MoveEnd::NoPassword);
            return Vec::new();
        };
        let Some(mut turn) = self.moves.turn.take() else {
            return Vec::new();
        };
        // Since the question, the line can be gone, or a person changed something.
        if self.check_turn(&turn) != Ok(true) {
            self.put_back(&turn);
            return Vec::new();
        }
        turn.stage = Stage::Tell;
        let key = turn.device;
        self.moves.turn = Some(turn);
        self.moves.is_due = true;
        self.with(key, |device| device.join(login, now))
    }

    /// The cell `keys` is gone, and a new one knows nothing of the question.
    pub(crate) fn keys_lost(&mut self) {
        let Some(turn) = &mut self.moves.turn else {
            return;
        };
        turn.number = None;
        if matches!(turn.stage, Stage::Ask(_)) {
            self.end_move(MoveEnd::NoPassword);
        }
    }

    /// Does the next step. `can_send` is false while no device can be reached. `questions`
    /// counts everything that `keys` is asked on its channel.
    pub fn go_on_moving(
        &mut self,
        can_send: bool,
        questions: &mut u32,
        now: Duration,
    ) -> Vec<Output> {
        if self.is_fixed() {
            self.give_up_moving();
        }
        let (rules, folders) = (&self.wifi_rules, &self.folders);
        let last = self.moves.last.as_ref();
        let running = last.filter(|last| last.end.is_none());
        for device in &mut self.all {
            if !matches!(device.wifi.state, MoveState::Still | MoveState::Tries) {
                let wanted = rules.wanted(folders, device);
                device.settle_wifi(wanted);
                let has_returned = device.wifi.can_return && device.wifi.state != MoveState::Away;
                if has_returned && let Some(running) = running {
                    device.wifi.can_return = false;
                    if !device.is_in(&running.network) {
                        device.wifi.state = MoveState::Waits;
                    }
                }
                if waits(device) && wanted != last.map(|last| &last.network) {
                    // Another rule counts for it by now, so nobody would ever tell it.
                    device.wifi.is_named = false;
                    device.wifi.state = MoveState::Still;
                }
            }
        }
        let mut outputs = Vec::new();
        self.moves.is_due = false;
        let had_turn = self.moves.has_turn();
        self.go_on_turn(can_send, questions, now, &mut outputs);
        if had_turn && !self.moves.has_turn() {
            // New firmware that a person wants can come before the next one.
            self.moves.is_due = self.moves.is_running();
        } else if can_send && !had_turn && !self.is_installing() {
            self.next_to_move(now);
            self.go_on_turn(can_send, questions, now, &mut outputs);
        }
        if self.moves.is_running() && !self.moves.has_turn() && !self.all.iter().any(waits) {
            self.end_move(MoveEnd::Done);
            self.moves.is_due = false;
        }
        let news = self.all.iter_mut().filter_map(Device::new_wifi);
        outputs.extend(news.map(DevicesEvent::DeviceWifi).map(Output::Chat));
        let report = self.moves.report(&self.all);
        if !self.moves.is_due && report != self.moves.shown {
            self.moves.shown = report.clone();
            outputs.extend(report.map(DevicesEvent::Moving).map(Output::Chat));
        }
        outputs
    }

    /// When [`Devices::go_on_moving`] has something to do at the latest.
    pub(crate) fn moving_deadline(&self) -> Option<Duration> {
        if self.moves.is_due {
            return Some(Duration::ZERO);
        }
        let turn = self.moves.turn.as_ref()?;
        match turn.stage {
            Stage::Meet(until) | Stage::Ask(until) => Some(until),
            Stage::Tell => {
                let device = self.all.iter().find(|device| device.key == turn.device);
                device
                    .is_none_or(Device::has_told)
                    .then_some(Duration::ZERO)
            }
            Stage::Look(until, again) => Some(again.map_or(until, |again| again.min(until))),
        }
    }

    /// For a chat that knows nothing.
    pub(crate) fn show_moving(&mut self) -> Vec<DevicesEvent> {
        // It does not know its own wish any more.
        self.moves.coming = None;
        let devices = self.all.iter_mut().map(Device::show_wifi);
        let mut events: Vec<DevicesEvent> = devices.map(DevicesEvent::DeviceWifi).collect();
        self.moves.shown = self.moving_now();
        events.extend(self.moves.shown.clone().map(DevicesEvent::Moving));
        events
    }

    /// How far the move is, or how the last one ended. It stays news for the chat.
    pub fn moving_now(&self) -> Option<Moving> {
        self.moves.report(&self.all)
    }

    /// Whether a device can be told as soon as nothing else goes on.
    pub(crate) fn has_next_to_move(&self) -> bool {
        self.moves.is_running() && self.all.iter().any(|device| self.can_be_next(device))
    }

    fn can_be_next(&self, device: &Device) -> bool {
        waits(device)
            && device.is_connected()
            && !device.is_updating()
            && !self.updating.has_turn(device.key)
            && !self.introducing.is_running_on(device.key)
    }

    fn find(&mut self, key: PublicKey) -> Option<&mut Device> {
        self.all.iter_mut().find(|device| device.key == key)
    }

    /// Chooses whose turn it is.
    fn next_to_move(&mut self, now: Duration) {
        let Some(last) = self.moves.last.as_ref().filter(|last| last.end.is_none()) else {
            return;
        };
        let (yes, is_first) = (last.yes, !last.is_proven);
        let order = |device: &&Device| {
            let wifi = &device.wifi;
            (
                wifi.has_failed,
                wifi.passes,
                // The first one has to be found again in the other Wi-Fi.
                is_first && !device.is_reached_inside(),
                core::cmp::Reverse(device.last_contact()),
            )
        };
        let all = self.all.iter().filter(|device| self.can_be_next(device));
        let Some(device) = all.min_by_key(order).map(|device| device.key) else {
            return;
        };
        self.moves.turn = Some(Turn {
            device,
            network: last.network.clone(),
            stage: Stage::Meet(now + MEET),
            yes,
            is_first,
            is_stopped: false,
            tries: 1,
            number: None,
        });
        if let Some(device) = self.find(device) {
            device.wifi.is_on_turn = true;
        }
    }

    /// Whether this device can be told now. `Ok(false)`: it is not ready yet. The error says
    /// what becomes of it without its turn.
    fn check_turn(&self, turn: &Turn) -> Result<bool, MoveState> {
        let device = self.all.iter().find(|device| device.key == turn.device);
        let device = device.ok_or(MoveState::Still)?;
        if self.wifi_rules.wanted(&self.folders, device) != Some(&turn.network) {
            return Err(MoveState::Still);
        }
        let is_free = !device.is_updating() && !self.introducing.is_running_on(turn.device);
        if !is_free || !device.is_ready_to_move() {
            return Ok(false);
        }
        if device.is_in(&turn.network) {
            return Err(MoveState::Still);
        }
        device.check_move().map_err(MoveState::NotMoved)?;
        Ok(true)
    }

    /// Goes on with the device whose turn it is, until it has to wait for something.
    fn go_on_turn(
        &mut self,
        can_send: bool,
        questions: &mut u32,
        now: Duration,
        outputs: &mut Vec<Output>,
    ) {
        while let Some(mut turn) = self.moves.turn.take() {
            let Some(device) = self.find(turn.device) else {
                // It is not in the list any more.
                return;
            };
            match turn.stage {
                Stage::Meet(until) => {
                    if !can_send || !device.is_connected() || now >= until {
                        return self.put_back(&turn);
                    }
                    match self.check_turn(&turn) {
                        Ok(true) => {
                            *questions = questions.wrapping_add(1);
                            let (number, name) = (*questions, turn.network.0.clone());
                            outputs.push(Output::Keys(DeviceWifiRequest::Give { number, name }));
                            turn.number = Some(number);
                            if let Some(last) = &self.moves.last {
                                (turn.yes, turn.is_first) = (last.yes, !last.is_proven);
                            }
                            turn.stage = Stage::Ask(now + KEYS);
                        }
                        Ok(false) => {}
                        Err(state) => return self.leave_out(&turn, state),
                    }
                    self.moves.turn = Some(turn);
                    return;
                }
                Stage::Ask(until) => {
                    self.moves.turn = Some(turn);
                    if now >= until {
                        self.end_move(MoveEnd::NoPassword);
                    }
                    return;
                }
                Stage::Tell => match device.take_told() {
                    None => {
                        self.moves.turn = Some(turn);
                        return;
                    }
                    Some(Told::Sent) => turn.stage = Stage::Look(now + AWAY, None),
                    Some(told) => {
                        let again = matches!(told, Told::Refused(Refusal::NotLeading { .. }));
                        if again && turn.tries < TRIES && !turn.is_stopped {
                            // It hears first whom it obeys.
                            turn.tries += 1;
                            turn.stage = Stage::Meet(now + MEET);
                            device.wifi.state = MoveState::Waits;
                        } else {
                            return self.not_told(&turn, told);
                        }
                    }
                },
                Stage::Look(until, again) => {
                    // While EvolOS cannot look, no time passes.
                    let until = if can_send { until } else { now + AWAY };
                    let is_late = now >= until;
                    // Without the right to look, one more try would not help.
                    let can_try = turn.tries < TRIES && !turn.is_stopped && device.rights.observe;
                    let state = match device.judge() {
                        Some(Judged::Joined) => MoveState::Still,
                        Some(Judged::WentBack(problem)) => MoveState::Failed(problem),
                        Some(Judged::Elsewhere) if can_try => {
                            turn.tries += 1;
                            turn.stage = Stage::Meet(now + MEET);
                            device.wifi.state = MoveState::Waits;
                            self.moves.turn = Some(turn);
                            continue;
                        }
                        Some(Judged::Elsewhere) => MoveState::NotMoved(DeviceProblem::Unconfirmed),
                        Some(Judged::Trying) if is_late => {
                            MoveState::NotMoved(DeviceProblem::Unconfirmed)
                        }
                        None if is_late => MoveState::Away,
                        Some(Judged::Trying) if again.is_none() => {
                            turn.stage = Stage::Look(until, Some(now + AGAIN));
                            self.moves.turn = Some(turn);
                            return;
                        }
                        _ => {
                            let key = turn.device;
                            let is_due = again.is_some_and(|again| now >= again);
                            let again = again.filter(|_| !is_due);
                            turn.stage = Stage::Look(until, again);
                            self.moves.turn = Some(turn);
                            if is_due {
                                outputs.extend(self.with(key, |device| device.ask_network(now)));
                            }
                            return;
                        }
                    };
                    return self.judged(&turn, state, outputs);
                }
            }
            self.moves.turn = Some(turn);
        }
    }

    /// The turn of this device is over.
    fn release(&mut self, turn: &Turn) {
        if let Some(device) = self.find(turn.device) {
            device.wifi.is_on_turn = false;
        }
    }

    /// Nobody told it anything, and it gets another turn later.
    fn put_back(&mut self, turn: &Turn) {
        self.release(turn);
        self.moves.is_due = true;
        let is_running = self.moves.is_running();
        if let Some(device) = self.find(turn.device) {
            let wifi = &mut device.wifi;
            wifi.passes = wifi.passes.saturating_add(1);
            if matches!(wifi.state, MoveState::Tries | MoveState::Waits) {
                wifi.state = if is_running && wifi.is_named {
                    MoveState::Waits
                } else {
                    MoveState::Still
                };
            }
        }
    }

    /// It gets no turn in this move.
    fn leave_out(&mut self, turn: &Turn, state: MoveState) {
        self.release(turn);
        let (rules, folders) = (&self.wifi_rules, &self.folders);
        let mut all = self.all.iter_mut();
        if let Some(device) = all.find(|device| device.key == turn.device) {
            // Another rule counts for it by now, so nobody agreed to this one.
            device.wifi.is_named &= rules.wanted(folders, device) == Some(&turn.network);
            device.wifi.state = state;
        }
    }

    /// It did not get the password, or did not want it, so it is where it was.
    fn not_told(&mut self, turn: &Turn, told: Told) {
        let problem = match told {
            Told::Refused(Refusal::OtherVersion | Refusal::NotUnderstood) => {
                DeviceProblem::OldFirmware
            }
            Told::Refused(refusal) => DeviceProblem::Refused(refusal),
            Told::NotSent(problem @ (DeviceProblem::OldFirmware | DeviceProblem::Missing(_))) => {
                problem
            }
            _ => return self.put_back(turn),
        };
        self.leave_out(turn, MoveState::NotMoved(problem));
        self.wait_again(turn);
    }

    /// EvolOS knows what became of a device that was told, or gives up. This decides
    /// whether others follow.
    fn judged(&mut self, turn: &Turn, state: MoveState, outputs: &mut Vec<Output>) {
        self.release(turn);
        let key = turn.device;
        if let Some(device) = self.find(key) {
            device.wifi.has_failed = state != MoveState::Still;
            device.wifi.state = state.clone();
        }
        let is_wrong = state == MoveState::Failed(NetworkProblem::Password);
        if let Some(number) = turn.number.filter(|_| turn.is_first) {
            // Later, `keys` knows that it is right, and a weak signal looks the same as a
            // wrong password.
            let says = match state {
                MoveState::Still => Some(DeviceWifiRequest::Works { number }),
                _ => is_wrong.then_some(DeviceWifiRequest::Fails { number }),
            };
            outputs.extend(says.map(Output::Keys));
        }
        if turn.is_stopped {
            return self.wait_again(turn);
        }
        match state {
            MoveState::Still => {
                let last = self.moves.last.as_mut();
                if let Some(last) = last.filter(|last| last.yes == turn.yes) {
                    last.is_proven = true;
                }
            }
            MoveState::Away => self.is_lost(turn),
            _ if turn.is_first => self.end_move(MoveEnd::First(key)),
            _ if is_wrong => self.end_move(MoveEnd::Password(key)),
            _ => {}
        }
    }

    /// A person agreed to a new move while this device still tried because of the last one.
    /// So it gets its turn in that one, if it is not lost.
    fn wait_again(&mut self, turn: &Turn) {
        let last = self.moves.last.as_ref().filter(|last| last.end.is_none());
        let Some(network) = last.map(|last| last.network.clone()) else {
            return;
        };
        if turn.is_stopped
            && let Some(device) = self.find(turn.device)
            && device.wifi.is_named
            && !device.is_in(&network)
        {
            if device.wifi.state == MoveState::Away {
                device.wifi.can_return = true;
            } else {
                device.wifi.state = MoveState::Waits;
            }
        }
    }
}

fn waits(device: &Device) -> bool {
    device.wifi.is_named && device.wifi.state == MoveState::Waits
}
