//! Nets of automations and the plans in them, see
//! docs/adr/0057-the-net-of-automations.md#several-nets
//!
//! A net says which devices belong together, and a plan says in one sentence what happens
//! by itself. Both are saved, so everything here keeps its form, and new variants stand at
//! the end.

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use serde::{Deserialize, Serialize};

use crate::{ControlProblem, MAX_DEVICES, Side, Tag, ThingId};

pub const MAX_NETS: usize = 16;
/// In all nets together.
pub const MAX_PLANS: usize = 200;
/// Bytes in the name of a net.
pub const MAX_NET_NAME: usize = 64;
/// Groups of device management that one net takes in.
pub const MAX_JOINED: usize = 16;
/// The first net. A person can give it another name.
pub const FIRST_NET: &str = "All";
/// Bytes in what a plan tells a person.
pub const MAX_TOLD: usize = 320;
/// Seconds that something stays on by itself, at most a day.
pub const LONGEST: u32 = 24 * 60 * 60;
pub const MINUTES_OF_DAY: u16 = 24 * 60;

/// Which devices come into a net by themselves, also later.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Joins {
    /// Only what a person puts in.
    Nothing,
    #[default]
    Everything,
    /// Each device with one of these tags, such as "Room: Kitchen".
    Tagged(Vec<Tag>),
}

/// Devices are named by their [`ThingId::owner`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Net {
    pub name: String,
    pub joins: Joins,
    /// Put in by a person. Both lists are in their order, and no device is in both.
    pub with: Vec<[u8; 16]>,
    /// Left out by a person, whatever its tags are.
    pub without: Vec<[u8; 16]>,
}

impl Default for Net {
    fn default() -> Self {
        Net {
            name: FIRST_NET.into(),
            joins: Joins::Everything,
            with: Vec::new(),
            without: Vec::new(),
        }
    }
}

impl Net {
    /// Whether a device with these tags belongs to it.
    pub fn has(&self, owner: &[u8; 16], tags: &[Tag]) -> bool {
        if self.without.contains(owner) {
            return false;
        }
        self.with.contains(owner) || self.joins.takes(tags)
    }

    /// A person puts the device in or leaves it out. What they said stays, also if the
    /// device gets other tags later.
    pub fn put(&mut self, owner: [u8; 16], is_in: bool, tags: &[Tag]) {
        self.with.retain(|one| *one != owner);
        self.without.retain(|one| *one != owner);
        if self.joins.takes(tags) != is_in {
            let list = if is_in {
                &mut self.with
            } else {
                &mut self.without
            };
            let place = list.partition_point(|one| *one < owner);
            list.insert(place, owner);
        }
    }

    pub fn is_good(&self) -> bool {
        let name = &self.name;
        let is_sorted = |all: &[[u8; 16]]| all.is_sorted_by(|one, next| one < next);
        (1..=MAX_NET_NAME).contains(&name.len())
            && name.trim() == name
            && !name.contains(char::is_control)
            && self.with.len() + self.without.len() <= MAX_DEVICES
            && is_sorted(&self.with)
            && is_sorted(&self.without)
            && !self.with.iter().any(|one| self.without.contains(one))
            && match &self.joins {
                Joins::Tagged(tags) => {
                    (1..=MAX_JOINED).contains(&tags.len()) && tags.iter().all(Tag::is_valid)
                }
                _ => true,
            }
    }
}

impl Joins {
    pub fn takes(&self, tags: &[Tag]) -> bool {
        match self {
            Joins::Nothing => false,
            Joins::Everything => true,
            Joins::Tagged(joined) => {
                (tags.iter()).any(|tag| joined.iter().any(|one| one.is_like(tag)))
            }
        }
    }
}

/// What starts a plan.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PlanStart {
    /// In minutes since midnight, on these days. Bit 0 is Monday.
    At { minute: u16, days: u8 },
    /// A contact goes on, or off.
    Contact { thing: ThingId, on: bool },
    /// A measured value gets above or below this many thousandths of its unit.
    Value {
        sensor: ThingId,
        side: Side,
        at: i32,
    },
    /// A single time, on this day of the place, counted from 1970. Once it has worked,
    /// Automation removes the plan.
    Once { day: u32, minute: u16 },
    /// When the sun sets at the place, or rises, on these days as in [`PlanStart::At`].
    /// `after` is how many minutes later, or earlier if it is negative.
    Sun { sets: bool, after: i16, days: u8 },
}

impl PlanStart {
    /// Whether it is a time, and not something that happens.
    pub fn is_time(&self) -> bool {
        matches!(
            self,
            PlanStart::At { .. } | PlanStart::Once { .. } | PlanStart::Sun { .. }
        )
    }
}

/// Days since 1970 that anybody could mean. This is in the year 2243.
pub const LAST_DAY: u32 = 100_000;
/// Minutes. Anything further away from sunrise or sunset has nothing to do with it.
pub const MOST_FROM_SUN: u16 = 3 * 60;

pub const EVERY_DAY: u8 = 0b111_1111;
pub const WORKDAYS: u8 = 0b001_1111;
pub const WEEKEND: u8 = 0b110_0000;

/// What a plan acts on.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Target {
    Output(ThingId),
    /// All outputs of the group with this number.
    Group(u32),
    /// The person, with the words that they want to read. Without any, they read what
    /// happened, so a time always needs some. Only with [`PlanDoes::Tells`].
    You(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PlanDoes {
    TurnsOn,
    TurnsOff,
    /// Off if it is on. If any output of a group is on, all of them go off.
    Turns,
    /// Seconds, then off again.
    OnFor(u32),
    /// On as long as the contact or the value is that way, and off afterwards. Not for a
    /// time of day.
    While,
    /// Only for [`Target::You`].
    Tells,
}

/// One automation: when this happens, that does it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub net: u32,
    pub start: PlanStart,
    /// Only from the first minute of the day up to the second one. The first can be the
    /// later one: then it is over midnight. Not for a time of day.
    pub between: Option<(u16, u16)>,
    pub target: Target,
    pub does: PlanDoes,
    /// A person can stop it for a while.
    pub runs: bool,
}

/// Why a plan cannot be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Senseless {
    Time,
    NoDay,
    /// How long something stays on.
    Long,
    /// The start is only a moment, so nothing can last as long as it does.
    WhileAMoment,
    /// A time of day only between other ones.
    Between,
    Name,
    /// There are none, they are too many, or nobody can read them.
    Words,
    /// Only a person can be told something, and nobody can turn them on.
    Together,
}

impl Plan {
    /// Whether anybody could mean this. Says nothing about whether its things exist.
    pub fn check(&self) -> Result<(), Senseless> {
        let is_name = |id: &ThingId| (1..=evolos_device::MAX_NAME).contains(&id.name.len());
        let is_at_time = self.start.is_time();
        match &self.start {
            PlanStart::At { minute, .. } | PlanStart::Once { minute, .. }
                if *minute >= MINUTES_OF_DAY =>
            {
                return Err(Senseless::Time);
            }
            PlanStart::Once { day, .. } if *day > LAST_DAY => return Err(Senseless::Time),
            PlanStart::Sun { after, .. } if after.unsigned_abs() > MOST_FROM_SUN => {
                return Err(Senseless::Time);
            }
            PlanStart::At { days, .. } | PlanStart::Sun { days, .. }
                if *days == 0 || *days > EVERY_DAY =>
            {
                return Err(Senseless::NoDay);
            }
            PlanStart::Contact { thing: id, .. } | PlanStart::Value { sensor: id, .. }
                if !is_name(id) =>
            {
                return Err(Senseless::Name);
            }
            _ => {}
        }
        if let Some((from, to)) = self.between
            && (is_at_time || from == to || from.max(to) >= MINUTES_OF_DAY)
        {
            return Err(Senseless::Between);
        }
        match self.does {
            PlanDoes::OnFor(seconds) if !(1..=LONGEST).contains(&seconds) => {
                return Err(Senseless::Long);
            }
            PlanDoes::While if is_at_time => return Err(Senseless::WhileAMoment),
            _ => {}
        }
        match (&self.target, self.does) {
            (Target::You(words), PlanDoes::Tells) => {
                let is_good = words.len() <= MAX_TOLD
                    && words.trim() == words
                    && !words.contains(char::is_control)
                    && !(is_at_time && words.is_empty());
                is_good.then_some(()).ok_or(Senseless::Words)
            }
            (Target::You(_), _) | (_, PlanDoes::Tells) => Err(Senseless::Together),
            (Target::Output(id), _) if !is_name(id) => Err(Senseless::Name),
            _ => Ok(()),
        }
    }
}

/// How it goes with a plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanState {
    /// It waits for its start.
    Ready,
    /// A person stopped it.
    Stopped,
    /// It has switched something on that it will switch off again.
    Running,
    /// Nobody has told Automation the time or the time zone.
    NoTime,
    /// The start does not exist any more.
    StartGone,
    /// The output or the group does not exist any more, or the group has no outputs.
    TargetGone,
    /// The device with the start is not reached, or there is no measurement.
    StartAway,
    /// The device with the output is not reached.
    TargetAway,
    /// The start or the output is on a device that is not in the net any more.
    NotInNet,
    /// Nobody said that the output cannot do harm. Only then may it switch by itself.
    MayHarm,
    /// The rights of the device do not allow it.
    NotAllowed,
    /// Its single time is over, and as far as Automation knows it did not start then. One
    /// that tells something can still do so.
    Missed,
    /// The device does it by itself, also while EvolOS is off.
    OnDevice,
    /// The device still does what was said before the last change.
    NotTaken,
}

/// What became of a plan when it started last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastRun {
    /// On the steady clock of all cells.
    pub at: Duration,
    /// `None` while the answer is still missing. With a group, the first problem counts.
    pub result: Option<Result<(), ControlProblem>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownPlan {
    /// Given by Automation. It stays over a restart, and no other plan gets it.
    pub number: u32,
    pub plan: Plan,
    pub state: PlanState,
    /// Since this start of EvolOS.
    pub last: Option<LastRun>,
}

/// A device that can be in nets. It can be there before anything is connected to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetDevice {
    /// The [`ThingId::owner`] of its things.
    pub owner: [u8; 16],
    pub name: String,
    /// What a person said about it in device management.
    pub tags: Vec<Tag>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AutomationEvent, AutomationRequest, ControlEvent, MAX_TAG, MAX_TAGS, link};
    use evolos_cell::api::MAX_MESSAGE;

    fn tag(text: &str) -> Tag {
        Tag::read(text).unwrap()
    }

    fn output() -> Target {
        Target::Output(ThingId {
            owner: [1; 16],
            name: "light".into(),
        })
    }

    fn at(minute: u16, days: u8) -> Plan {
        Plan {
            net: 1,
            start: PlanStart::At { minute, days },
            between: None,
            target: output(),
            does: PlanDoes::TurnsOn,
            runs: true,
        }
    }

    #[test]
    fn a_device_comes_in_by_itself_or_by_hand() {
        let kitchen = [tag("Room: Kitchen")];
        let mut net = Net::default();
        assert!(net.has(&[1; 16], &[]) && net.is_good());
        net.put([1; 16], false, &[]);
        assert!(!net.has(&[1; 16], &kitchen), "it stays out");
        net.put([1; 16], true, &[]);
        assert_eq!(net, Net::default(), "nothing is left of it");

        net.joins = Joins::Tagged(kitchen.to_vec());
        assert!(net.has(&[1; 16], &kitchen) && !net.has(&[2; 16], &[]));
        net.put([3; 16], true, &[]);
        net.put([2; 16], true, &[]);
        assert!(net.has(&[2; 16], &[]) && net.is_good());

        net.joins = Joins::Nothing;
        assert!(net.has(&[3; 16], &[]) && !net.has(&[1; 16], &kitchen));
    }

    /// None of them goes in parts.
    #[test]
    fn the_longest_device_and_plan_fit_into_a_message() {
        let part = || "x".repeat(MAX_TAG);
        let tag = Tag {
            group: Some(part()),
            value: part(),
        };
        let device = NetDevice {
            owner: [0xFF; 16],
            name: "x".repeat(evolos_device::MAX_NAME),
            tags: alloc::vec![tag; MAX_TAGS],
        };
        let event = ControlEvent::Device(device.clone());
        assert!(link::encode(&event).len() <= MAX_MESSAGE);
        let event = AutomationEvent::NetDevice(device);
        assert!(link::encode(&event).len() <= MAX_MESSAGE);
        let id = || ThingId {
            owner: [0xFF; 16],
            name: "x".repeat(evolos_device::MAX_NAME),
        };
        let plan = Plan {
            net: u32::MAX,
            start: PlanStart::Value {
                sensor: id(),
                side: Side::Below,
                at: i32::MIN,
            },
            between: Some((1439, 1438)),
            target: Target::Output(id()),
            does: PlanDoes::OnFor(LONGEST),
            runs: true,
        };
        let tells = Plan {
            target: Target::You("x".repeat(MAX_TOLD)),
            does: PlanDoes::Tells,
            ..plan.clone()
        };
        for plan in [plan, tells] {
            assert_eq!(plan.check(), Ok(()));
            let request = AutomationRequest::SavePlan {
                id: u32::MAX,
                number: Some(u32::MAX),
                plan,
            };
            assert!(link::encode(&request).len() <= MAX_MESSAGE);
        }
    }

    #[test]
    fn a_strange_net_is_not_good() {
        let good = Net::default();
        for name in ["", " All", "a\nb", &"x".repeat(MAX_NET_NAME + 1)] {
            let net = Net {
                name: name.into(),
                ..good.clone()
            };
            assert!(!net.is_good(), "{name:?}");
        }
        let both = Net {
            with: [[1; 16]].into(),
            without: [[1; 16]].into(),
            ..good.clone()
        };
        let unsorted = Net {
            with: [[2; 16], [1; 16]].into(),
            ..good.clone()
        };
        let empty = Net {
            joins: Joins::Tagged(Vec::new()),
            ..good
        };
        assert!(!both.is_good() && !unsorted.is_good() && !empty.is_good());
    }

    #[test]
    fn a_plan_has_to_make_sense() {
        assert_eq!(at(1439, EVERY_DAY).check(), Ok(()));
        assert_eq!(at(1440, EVERY_DAY).check(), Err(Senseless::Time));
        assert_eq!(at(0, 0).check(), Err(Senseless::NoDay));
        assert_eq!(at(0, 0x80).check(), Err(Senseless::NoDay));
        let once = |day, minute, does| Plan {
            start: PlanStart::Once { day, minute },
            does,
            ..at(0, WORKDAYS)
        };
        let turns = PlanDoes::TurnsOn;
        assert_eq!(once(LAST_DAY, 1439, turns).check(), Ok(()));
        assert_eq!(once(LAST_DAY + 1, 0, turns).check(), Err(Senseless::Time));
        assert_eq!(once(0, 1440, turns).check(), Err(Senseless::Time));
        let lasts = once(0, 0, PlanDoes::While);
        assert_eq!(lasts.check(), Err(Senseless::WhileAMoment));
        let sun = |after, days, does| Plan {
            start: PlanStart::Sun {
                sets: true,
                after,
                days,
            },
            does,
            ..at(0, WORKDAYS)
        };
        let most = MOST_FROM_SUN as i16;
        assert_eq!(sun(-most, EVERY_DAY, turns).check(), Ok(()));
        assert_eq!(sun(most, WEEKEND, turns).check(), Ok(()));
        for after in [most + 1, -most - 1, i16::MIN] {
            assert_eq!(sun(after, 1, turns).check(), Err(Senseless::Time));
        }
        assert_eq!(sun(0, 0, turns).check(), Err(Senseless::NoDay));
        assert_eq!(sun(0, 0x80, turns).check(), Err(Senseless::NoDay));
        let lasts = sun(0, 1, PlanDoes::While);
        assert_eq!(lasts.check(), Err(Senseless::WhileAMoment));
        let with = |does| Plan {
            does,
            ..at(0, WORKDAYS)
        };
        assert_eq!(with(PlanDoes::While).check(), Err(Senseless::WhileAMoment));
        assert_eq!(with(PlanDoes::OnFor(0)).check(), Err(Senseless::Long));
        assert_eq!(
            with(PlanDoes::OnFor(LONGEST + 1)).check(),
            Err(Senseless::Long)
        );
        let contact = |between| Plan {
            start: PlanStart::Contact {
                thing: ThingId {
                    owner: [1; 16],
                    name: "door".into(),
                },
                on: true,
            },
            between,
            ..with(PlanDoes::While)
        };
        assert_eq!(contact(None).check(), Ok(()));
        assert_eq!(contact(Some((1320, 360))).check(), Ok(()));
        assert_eq!(contact(Some((60, 60))).check(), Err(Senseless::Between));
        assert_eq!(contact(Some((60, 1440))).check(), Err(Senseless::Between));
        let time = Plan {
            between: Some((0, 60)),
            ..at(0, WEEKEND)
        };
        assert_eq!(time.check(), Err(Senseless::Between));
    }

    #[test]
    fn a_person_can_be_told_something_that_they_can_read() {
        let door = PlanStart::Contact {
            thing: ThingId {
                owner: [1; 16],
                name: "door".into(),
            },
            on: true,
        };
        let tells = |start: &PlanStart, words: &str| Plan {
            start: start.clone(),
            target: Target::You(words.into()),
            does: PlanDoes::Tells,
            ..at(0, EVERY_DAY)
        };
        let time = at(0, EVERY_DAY).start;
        assert_eq!(tells(&door, "").check(), Ok(()), "that it opened");
        assert_eq!(tells(&time, "").check(), Err(Senseless::Words));
        for start in [&door, &time] {
            assert_eq!(tells(start, "Der Müll ist dran!").check(), Ok(()));
            for bad in [" ", " a", "a\nb", &"x".repeat(MAX_TOLD + 1)] {
                assert_eq!(tells(start, bad).check(), Err(Senseless::Words), "{bad:?}");
            }
        }
        let on = Plan {
            does: PlanDoes::TurnsOn,
            ..tells(&door, "")
        };
        let lamp = Plan {
            target: output(),
            ..tells(&door, "")
        };
        assert_eq!(on.check(), Err(Senseless::Together));
        assert_eq!(lamp.check(), Err(Senseless::Together));
    }
}
