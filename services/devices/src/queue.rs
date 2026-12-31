//! What waits for the chat. A chat that hangs must not stop the managers of the unit
//! from reaching this computer, so the queue stays short by itself: what a newer
//! event replaces goes.

use alloc::{
    boxed::Box,
    collections::{BTreeSet, VecDeque},
    string::String,
    vec::Vec,
};
use evolos_device::MAX_FUNCTIONS;
use evolos_protocol::{DevicesEvent, Introduction, MAX_DEVICES, Probed};

/// More would wait for a chat that does not listen.
const LONG: usize = 64;
/// Twice the longest list that a chat gets at its start. Without a chat that hangs
/// and somebody in the unit who wants to do harm, there are never so many.
const FULL: usize = 2 * MAX_DEVICES * (MAX_FUNCTIONS + 3);

pub struct Queue {
    events: VecDeque<DevicesEvent>,
    /// With so many, it looks for old ones again.
    limit: usize,
}

impl Default for Queue {
    fn default() -> Self {
        Queue {
            events: VecDeque::new(),
            limit: LONG,
        }
    }
}

impl Queue {
    pub fn push(&mut self, event: DevicesEvent) {
        self.events.push_back(event);
        if self.events.len() >= self.limit {
            self.shorten();
            // So each event is looked at only a few times.
            self.limit = LONG.max(2 * self.events.len());
        }
    }

    pub fn pop(&mut self) -> Option<DevicesEvent> {
        self.events.pop_front()
    }

    pub fn clear(&mut self) {
        *self = Queue::default();
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Whoever can wait should not add more now.
    pub fn is_long(&self) -> bool {
        self.events.len() >= LONG
    }

    /// Nobody may add more.
    pub fn is_full(&self) -> bool {
        self.events.len() >= FULL
    }

    fn shorten(&mut self) {
        let mut later = BTreeSet::new();
        let mut kept = Vec::new();
        while let Some(event) = self.events.pop_back() {
            let is_old = subject(&event).is_some_and(|subject| later.contains(&subject));
            later.extend(replaced(&event).into_iter().flatten());
            if !is_old {
                kept.push(event);
            }
        }
        self.events.extend(kept.into_iter().rev());
    }
}

impl Extend<DevicesEvent> for Queue {
    fn extend<T: IntoIterator<Item = DevicesEvent>>(&mut self, events: T) {
        events.into_iter().for_each(|event| self.push(event));
    }
}

/// Of a device or a computer.
type Key = [u8; 32];

/// What an event is about, if only the newest one of these counts.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Subject {
    Folders,
    Unit,
    Question,
    Choice,
    State,
    RemoteQuestion,
    Update,
    Restart,
    Pc(Key),
    Session,
    Away(u32),
    /// With its functions, which follow it.
    Device(Key),
    /// The details of its page, with the parts that follow.
    Page(Key),
    Picture(Key),
    Removed(Key),
    /// Which Wi-Fi devices should use, in parts.
    Rules,
    /// The Wi-Fi of this device.
    Wifi(Key),
    Moving,
    Port(u32),
    /// What the device at this port says.
    Met(u32),
    /// What the helper measures now, for the request with this number.
    Voltage(u32),
    /// How far a board is that gets EvolOS Embedded. The last one says how it ended.
    Board(u32),
    Desk,
    /// Something about this device was not done, or about the folders, the unit or a move.
    NotTaken(Option<Key>),
    /// Which device asks which other one, for what, and under which name.
    Introduction(Box<(Key, String, Key, String)>),
}

fn subject(event: &DevicesEvent) -> Option<Subject> {
    // Without `_`: a new event that comes again and again must not pile up here for hours.
    Some(match *event {
        DevicesEvent::Folders(_) => Subject::Folders,
        DevicesEvent::Unit(_) => Subject::Unit,
        DevicesEvent::Question(_) => Subject::Question,
        DevicesEvent::Remote { .. } => Subject::Choice,
        DevicesEvent::AskState => Subject::State,
        DevicesEvent::RemoteQuestion(_) => Subject::RemoteQuestion,
        DevicesEvent::Update(_) => Subject::Update,
        DevicesEvent::Restart { .. } => Subject::Restart,
        DevicesEvent::Pc { key, .. } => Subject::Pc(key.0),
        DevicesEvent::Session(_) => Subject::Session,
        DevicesEvent::Away { id, .. } => Subject::Away(id),
        DevicesEvent::Device(ref info) => Subject::Device(info.key.0),
        DevicesEvent::Function { device, .. } | DevicesEvent::Changed { device, .. } => {
            Subject::Device(device.0)
        }
        DevicesEvent::Details { device, .. } | DevicesEvent::Part { device, .. } => {
            Subject::Page(device.0)
        }
        DevicesEvent::Picture { device, .. } => Subject::Picture(device.0),
        DevicesEvent::Removed(device) => Subject::Removed(device.0),
        DevicesEvent::WifiRules { .. } => Subject::Rules,
        DevicesEvent::DeviceWifi(ref wifi) => Subject::Wifi(wifi.device.0),
        DevicesEvent::Moving(_) => Subject::Moving,
        DevicesEvent::Plugged(ref plugged) => Subject::Port(plugged.port),
        DevicesEvent::Met(ref met) => Subject::Met(met.port),
        DevicesEvent::Probed {
            id,
            probed: Probed::Voltage(_),
        } => Subject::Voltage(id),
        DevicesEvent::Installing { id, .. } => Subject::Board(id),
        DevicesEvent::Desk(_) => Subject::Desk,
        DevicesEvent::NotTaken { device, .. } => Subject::NotTaken(device.map(|key| key.0)),
        DevicesEvent::Introduced(ref info) => between(&info.introduction),
        DevicesEvent::IntroductionEnded(ref introduction) => between(introduction),
        // Somebody waits for each of the others, or it says what happened.
        DevicesEvent::KeepsWifi(_)
        | DevicesEvent::Unplugged(_)
        | DevicesEvent::State { .. }
        | DevicesEvent::Described { .. }
        | DevicesEvent::Failed { .. }
        | DevicesEvent::Done { .. }
        | DevicesEvent::Pairing { .. }
        | DevicesEvent::Paired { .. }
        | DevicesEvent::NotPaired { .. }
        | DevicesEvent::UnitFound { .. }
        | DevicesEvent::UnitsSearched
        | DevicesEvent::Joining(_)
        | DevicesEvent::Changing(_)
        | DevicesEvent::Overruled { .. }
        | DevicesEvent::NotIntroduced { .. }
        | DevicesEvent::Probed { .. }
        | DevicesEvent::Ordered { .. }
        | DevicesEvent::Visits { .. } => return None,
    })
}

/// It exists with some state, or it is over.
fn between(what: &Introduction) -> Subject {
    let Introduction {
        asks,
        name,
        acts,
        function,
    } = what.clone();
    Subject::Introduction(Box::new((asks.0, name, acts.0, function)))
}

/// What does not count any more if it came before this one.
fn replaced(event: &DevicesEvent) -> [Option<Subject>; 5] {
    match *event {
        // They only follow the one that replaces.
        DevicesEvent::Function { .. }
        | DevicesEvent::Changed { .. }
        | DevicesEvent::Part { .. }
        | DevicesEvent::WifiRules { first: false, .. } => [const { None }; 5],
        DevicesEvent::Picture { start, .. } if start != 0 => [const { None }; 5],
        DevicesEvent::Removed(device) => [
            Subject::Removed(device.0),
            Subject::Device(device.0),
            Subject::Page(device.0),
            Subject::Picture(device.0),
            Subject::Wifi(device.0),
        ]
        .map(Some),
        DevicesEvent::Unplugged(port) => [
            Some(Subject::Port(port)),
            Some(Subject::Met(port)),
            None,
            None,
            None,
        ],
        _ => [subject(event), None, None, None, None],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{device::Device, managers_tests::device, tests::output};
    use alloc::vec;
    use evolos_device::{PublicKey, Voltage};
    use evolos_protocol::{
        BoardStep, DeskState, DeviceProblem, DeviceWifi, FunctionInfo, IntroductionInfo,
        IntroductionState, MoveState, MoveStep, Moving, PcOrder, ProbeProblem, RemoteAway,
        RemoteEnd, RemoteQuestion, RemoteSession, RemoteWish, Said, Tag, What, WifiName, WifiRule,
    };

    /// What the chat gets for one device.
    fn block(key: PublicKey, name: &str, functions: u8) -> Vec<DevicesEvent> {
        let mut first = Device::new(key, name.into(), &[]).show();
        let [DevicesEvent::Device(info)] = &mut first[..] else {
            panic!("{first:?}");
        };
        info.functions = functions;
        let function = |index| DevicesEvent::Function {
            device: key,
            index,
            function: FunctionInfo {
                function: output("light", 8),
                said: Said::default(),
                on: None,
            },
        };
        first.extend((0..functions).map(function));
        first
    }

    fn all(mut queue: Queue) -> Vec<DevicesEvent> {
        core::iter::from_fn(|| queue.pop()).collect()
    }

    fn question(number: u32) -> DevicesEvent {
        DevicesEvent::RemoteQuestion(Some(RemoteQuestion {
            number,
            from: "Kitchen".into(),
            wish: RemoteWish::Order(PcOrder::Restart),
            seconds: Some(60),
        }))
    }

    #[test]
    fn nothing_is_lost_for_a_chat_that_is_only_slow() {
        let mut queue = Queue::default();
        let mut expected = Vec::new();
        for at in 0..MAX_DEVICES {
            expected.extend(block(device(at), "Lamp", MAX_FUNCTIONS as u8));
        }
        queue.extend(expected.clone());
        assert!(queue.is_long() && !queue.is_full());
        assert_eq!(all(queue), expected);
    }

    #[test]
    fn a_chat_that_hangs_gets_only_the_newest() {
        let mut queue = Queue::default();
        for round in 0..5000 {
            let functions = (round % 3) as u8;
            queue.extend(block(device(round % 4), &format!("{round}"), functions));
            queue.push(DevicesEvent::Unit(None));
            queue.push(question(round as u32));
            queue.push(DevicesEvent::RemoteQuestion(None));
            queue.push(DevicesEvent::AskState);
            assert!(queue.events.len() <= 2 * LONG, "{}", queue.events.len());
        }
        queue.shorten();
        let mut expected = Vec::new();
        for round in 4996..5000 {
            expected.extend(block(
                device(round % 4),
                &format!("{round}"),
                (round % 3) as u8,
            ));
        }
        expected.extend([
            DevicesEvent::Unit(None),
            DevicesEvent::RemoteQuestion(None),
            DevicesEvent::AskState,
        ]);
        assert_eq!(all(queue), expected);
    }

    /// A manager can come back again and again. The end of each own session stays.
    #[test]
    fn of_all_sessions_only_the_last_one_matters() {
        let session = |end| {
            DevicesEvent::Session(RemoteSession {
                with: "Study".into(),
                what: What::See,
                layout: "us".into(),
                end,
            })
        };
        let away = |id, state| DevicesEvent::Away { id, state };
        let mut queue = Queue::default();
        for _ in 0..1000 {
            queue.extend([session(None), session(Some(RemoteEnd::Closed))]);
            queue.extend([away(1, RemoteAway::Calls), away(1, RemoteAway::Asks)]);
            queue.push(away(1, RemoteAway::Ended(RemoteEnd::Closed)));
            queue.push(away(2, RemoteAway::Calls));
            assert!(queue.events.len() <= 2 * LONG, "{}", queue.events.len());
        }
        queue.shorten();
        let expected = [
            session(Some(RemoteEnd::Closed)),
            away(1, RemoteAway::Ended(RemoteEnd::Closed)),
            away(2, RemoteAway::Calls),
        ];
        assert_eq!(all(queue), expected);
    }

    #[test]
    fn a_device_that_is_gone_stays_gone() {
        let mut queue = Queue::default();
        let gone = DevicesEvent::Removed(device(1));
        queue.extend(block(device(1), "Old", 2));
        queue.push(gone.clone());
        queue.extend(block(device(1), "New", 1));
        queue.extend(block(device(2), "Other", 1));
        queue.push(DevicesEvent::Removed(device(2)));
        queue.shorten();
        let mut expected = vec![gone];
        expected.extend(block(device(1), "New", 1));
        expected.push(DevicesEvent::Removed(device(2)));
        assert_eq!(all(queue), expected);
    }

    /// The rules come in two parts, and a move of hundreds of devices takes hours.
    #[test]
    fn of_a_long_move_only_the_newest_matters() {
        let network = || WifiName("Garage".into());
        let rules = |first, name: &str| DevicesEvent::WifiRules {
            first,
            rules: vec![WifiRule {
                place: Tag::read(name),
                network: network(),
            }],
            last: !first,
        };
        let wifi = |at, state| {
            DevicesEvent::DeviceWifi(DeviceWifi {
                device: device(at),
                has: Some(network()),
                state,
            })
        };
        let moving = |done| {
            DevicesEvent::Moving(Moving {
                network: network(),
                done,
                all: 1000,
                step: MoveStep::At(device(1)),
            })
        };
        let mut queue = Queue::default();
        for round in 0..1000 {
            queue.extend([rules(true, "Room: Lab"), rules(false, "Room: Gate")]);
            queue.extend([wifi(1, MoveState::Tries), wifi(2, MoveState::Waits)]);
            queue.push(moving(round));
            assert!(queue.events.len() <= 2 * LONG, "{}", queue.events.len());
        }
        queue.push(DevicesEvent::Removed(device(2)));
        queue.shorten();
        let expected = [
            rules(true, "Room: Lab"),
            rules(false, "Room: Gate"),
            wifi(1, MoveState::Tries),
            moving(999),
            DevicesEvent::Removed(device(2)),
        ];
        assert_eq!(all(queue), expected);
    }

    /// Somebody can switch between two pages for hours, and whoever changes the devices from
    /// another computer can fail with each of them.
    #[test]
    fn what_comes_again_and_again_does_not_pile_up() {
        let what = |name: &str, function: &str| Introduction {
            asks: device(1),
            name: name.into(),
            acts: device(2),
            function: function.into(),
        };
        let known = |what| {
            DevicesEvent::Introduced(IntroductionInfo {
                introduction: what,
                state: IntroductionState::Known,
            })
        };
        let not_taken = |at: Option<usize>, problem| DevicesEvent::NotTaken {
            device: at.map(device),
            problem,
        };
        let mut queue = Queue::default();
        for _ in 0..1000 {
            queue.push(DevicesEvent::Desk(DeskState::Asking));
            queue.push(known(what("lamp", "light")));
            queue.push(DevicesEvent::IntroductionEnded(what("lamp", "light")));
            queue.push(DevicesEvent::IntroductionEnded(what("pump", "light")));
            queue.push(known(what("pump", "light")));
            queue.push(known(what("lamp", "pump")));
            queue.push(not_taken(None, DeviceProblem::Busy));
            queue.push(not_taken(Some(1), DeviceProblem::Busy));
            queue.push(not_taken(Some(1), DeviceProblem::LineEnded));
            queue.push(not_taken(Some(2), DeviceProblem::Busy));
            queue.push(DevicesEvent::Desk(DeskState::Open));
            assert!(queue.events.len() <= 2 * LONG, "{}", queue.events.len());
        }
        queue.shorten();
        let expected = [
            DevicesEvent::IntroductionEnded(what("lamp", "light")),
            known(what("pump", "light")),
            known(what("lamp", "pump")),
            not_taken(None, DeviceProblem::Busy),
            not_taken(Some(1), DeviceProblem::LineEnded),
            not_taken(Some(2), DeviceProblem::Busy),
            DevicesEvent::Desk(DeskState::Open),
        ];
        assert_eq!(all(queue), expected);
    }

    #[test]
    fn every_answer_stays() {
        let mut queue = Queue::default();
        let answers: Vec<_> = (0..1000).map(|id| DevicesEvent::Done { id }).collect();
        queue.extend(answers.clone());
        assert_eq!(all(queue), answers);
    }

    /// It measures several times each second.
    #[test]
    fn the_helper_measures_on_while_the_chat_hangs() {
        let probed = |id, probed| DevicesEvent::Probed { id, probed };
        let voltage = |id, mean| {
            let (low, high) = (mean, mean);
            probed(id, Probed::Voltage(Voltage { low, mean, high }))
        };
        let step = |step| DevicesEvent::Installing { id: 3, step };
        let heard = |text: &str| {
            let (text, speed, is_unclear) = (text.into(), 115_200, false);
            let heard = Probed::Heard {
                speed,
                text,
                is_unclear,
            };
            probed(2, heard)
        };
        let mut queue = Queue::default();
        for round in 0..1000 {
            queue.push(voltage(1, round));
            queue.push(step(BoardStep::Writing {
                percent: (round / 10) as u8,
            }));
            assert!(queue.events.len() <= 2 * LONG, "{}", queue.events.len());
        }
        let last = [
            probed(1, Probed::Failed(ProbeProblem::Unplugged)),
            probed(2, Probed::Listening),
            heard("U-Boot"),
            heard("2013"),
            step(BoardStep::Done),
        ];
        queue.extend(last.clone());
        queue.shorten();
        let mut expected = vec![voltage(1, 999)];
        expected.extend(last);
        assert_eq!(all(queue), expected);
    }

    /// Somebody in the unit can invent devices without an end.
    #[test]
    fn it_says_when_nobody_may_add_more() {
        let mut queue = Queue::default();
        let mut count = 0;
        while !queue.is_full() {
            queue.push(DevicesEvent::Removed(device(count)));
            count += 1;
        }
        assert_eq!(count, FULL);
        queue.clear();
        assert!(queue.is_empty() && !queue.is_long());
        assert_eq!(queue.limit, LONG);
    }
}
