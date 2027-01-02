//! What two EvolOS say to each other if one of them has the devices and the other
//! one runs Automation: docs/adr/0056-automation-beside-devices.md
//!
//! It arrives as an [`Act::Message`](evolos_unit::Act::Message), so it was
//! encrypted and only a member of the unit can have sent it. The two can have different
//! versions, so everything here keeps its form, and new ones stand at the end.

use alloc::{boxed::Box, vec::Vec};
use core::time::Duration;
use evolos_protocol::{ControlEvent, NotKept, OutputRule, Question, ThingId};
use serde::{Deserialize, Serialize};

/// More events are not on their way at once, so a slow network piles up nothing.
pub const ON_WAY: u8 = 32;

/// From the EvolOS that runs Automation to the active manager.
///
/// `stream` counts up with each [`ToLeader::Begin`]. What belongs to another
/// stream than the last one is not looked at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToLeader {
    /// Everything anew. Counts only with the number of the record that the active
    /// manager has, see [`evolos_unit::Follower::number`].
    Begin { number: u32, stream: u32 },
    /// Automation there wants to switch something.
    Wish {
        stream: u32,
        id: u32,
        thing: ThingId,
        on: bool,
    },
    /// What Automation has to remember, as a whole and in pieces of at most
    /// [`evolos_unit::PART`] bytes. The next one waits for [`FromLeader::Taken`].
    State {
        stream: u32,
        data: Vec<u8>,
        last: bool,
    },
    /// Its Automation has taken so many more events.
    Heard { stream: u32, count: u8 },
    /// What the person there said to the question with this number. Comes only
    /// from the channel of the chat, never from Automation.
    Answer {
        stream: u32,
        number: u32,
        agreed: bool,
    },
    /// Comes right before the [`ToLeader::Begin`] with the same number: this EvolOS
    /// knows [`ControlEvent::Sensor`], [`ControlEvent::SensorGone`] and
    /// [`ControlEvent::Bus`]. An older one would not count them, and then no more events
    /// may be on their way.
    Sensors { stream: u32 },
    /// Comes before the [`ToLeader::Begin`] with the same number as well: this EvolOS
    /// knows the word with the same name from the other side, and [`FromLeader::Kept`].
    Confirms { stream: u32 },
    /// A person wrote something in the next [`ToLeader::State`], so it does not wait for
    /// its turn. Only to whoever said [`FromLeader::Confirms`].
    AtOnce { stream: u32 },
    /// Comes before the [`ToLeader::Begin`] with the same number, for the same reason as
    /// [`ToLeader::Sensors`]: this EvolOS knows [`ControlEvent::Device`] and
    /// [`ControlEvent::DeviceGone`].
    Names { stream: u32 },
    /// Comes before the [`ToLeader::Begin`] with the same number as well: this EvolOS
    /// knows the word with the same name from the other side, [`ControlEvent::Rule`] and
    /// [`ControlEvent::Ruled`].
    Rules { stream: u32 },
    /// As [`evolos_protocol::ControlRequest::KeepRule`], with the new rule and the one
    /// before. This and the next one only to whoever said [`FromLeader::Rules`].
    KeepRule {
        stream: u32,
        id: u32,
        output: ThingId,
        rules: Box<[Option<OutputRule>; 2]>,
    },
    Resume {
        stream: u32,
        id: u32,
        output: ThingId,
    },
}

/// From the active manager to the EvolOS that runs Automation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FromLeader {
    Event {
        stream: u32,
        /// On the clock of the active manager, only to know how old a measurement
        /// is.
        sent: Duration,
        event: ControlEvent,
    },
    /// For the chat there. `None` means that nobody waits for an answer any more.
    Question {
        stream: u32,
        question: Option<Question>,
    },
    /// The last piece of a [`ToLeader::State`] has arrived.
    Taken { stream: u32 },
    /// The first answer to whoever said [`ToLeader::Confirms`]: each whole state gets a
    /// [`FromLeader::Kept`]. Without this word, nobody ever says what became of one.
    Confirms { stream: u32 },
    /// What became of the first so many whole states of this visit, except for those with
    /// an answer already. `Ok`: the stick here has the last one of them, or a newer one.
    Kept {
        stream: u32,
        states: u32,
        result: Result<(), NotKept>,
    },
    /// An answer to whoever said [`ToLeader::Rules`]: devices can get rules from there.
    Rules { stream: u32 },
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use evolos_device::{MAX_NAME, PublicKey};
    use evolos_protocol::{
        ControlProblem, DeviceSensor, DeviceThing, Harm, MAX_SAID, MAX_TAG, MAX_TAGS, MAX_WISHES,
        NetDevice, OutputRule, RuleWhen, Tag, ThingKind,
    };
    use evolos_unit::{Follower, MOST_MESSAGE, PART, WINDOW};
    use std::fmt::Debug;

    use crate::desk;

    fn lamp() -> ThingId {
        ThingId {
            owner: [7; 16],
            name: "lamp".into(),
        }
    }

    fn tag(group: Option<&str>, value: &str) -> Tag {
        Tag {
            group: group.map(Into::into),
            value: value.into(),
        }
    }

    fn check<T>(message: &T, bytes: &[&[u8]])
    where
        T: Serialize + for<'a> Deserialize<'a> + PartialEq + Debug,
    {
        let bytes = bytes.concat();
        assert_eq!(postcard::to_allocvec(message).unwrap(), bytes);
        let (read, rest) = postcard::take_from_bytes::<T>(&bytes).unwrap();
        assert_eq!((&read, rest), (message, &[][..]));
    }

    /// Another version of EvolOS says it like this.
    #[test]
    fn the_bytes_to_the_leader_stay_as_they_are() {
        let (number, stream) = (300, 5);
        check(&ToLeader::Begin { number, stream }, &[&[0, 0xAC, 2, 5]]);
        let wish = ToLeader::Wish {
            stream,
            id: 6,
            thing: lamp(),
            on: true,
        };
        check(&wish, &[&[1, 5, 6], &[7; 16], b"\x04lamp", &[1]]);
        let state = ToLeader::State {
            stream,
            data: vec![8, 9],
            last: true,
        };
        check(&state, &[&[2, 5, 2, 8, 9, 1]]);
        check(&ToLeader::Heard { stream, count: 32 }, &[&[3, 5, 32]]);
        let answer = ToLeader::Answer {
            stream,
            number,
            agreed: true,
        };
        check(&answer, &[&[4, 5, 0xAC, 2, 1]]);
        check(&ToLeader::Sensors { stream }, &[&[5, 5]]);
        check(&ToLeader::Confirms { stream }, &[&[6, 5]]);
        check(&ToLeader::AtOnce { stream }, &[&[7, 5]]);
        check(&ToLeader::Names { stream }, &[&[8, 5]]);
        check(&ToLeader::Rules { stream }, &[&[9, 5]]);
        let blinks = OutputRule {
            runs: true,
            when: RuleWhen::Repeat { on: 300, off: 5 },
            longest: None,
        };
        let keep = ToLeader::KeepRule {
            stream,
            id: 6,
            output: lamp(),
            rules: Box::new([Some(blinks), None]),
        };
        let rules: &[u8] = &[1, 1, 2, 0xAC, 2, 5, 0, 0];
        check(&keep, &[&[10, 5, 6], &[7; 16], b"\x04lamp", rules]);
        let resume = ToLeader::Resume {
            stream,
            id: 6,
            output: lamp(),
        };
        check(&resume, &[&[11, 5, 6], &[7; 16], b"\x04lamp"]);
    }

    #[test]
    fn the_bytes_from_the_leader_stay_as_they_are() {
        let thing = DeviceThing {
            id: lamp(),
            kind: ThingKind::Contact,
            about: "in".into(),
            harm: Harm::Possible,
            device: "Hall".into(),
            room: Some("Up".into()),
            on: Some(true),
            measured: Some(Duration::new(2, 3)),
            is_reached: true,
            may_switch: false,
        };
        let named: [&[u8]; 9] = [
            &[7; 16],
            b"\x04lamp",
            &[1],
            b"\x02in",
            &[2],
            b"\x04Hall",
            b"\x01\x02Up",
            &[1, 1, 1, 2, 3],
            &[1, 0],
        ];
        let named = named.concat();
        let id = 6;
        let sensor = DeviceSensor {
            id: lamp(),
            part: "BH".into(),
            is_certain: true,
            what: "light".into(),
            unit: "lx".into(),
            thousandths: Some(-2),
            measured: None,
            device: "Hall".into(),
            room: None,
            is_reached: true,
        };
        let measured: [&[u8]; 8] = [
            &[7; 16],
            b"\x04lamp",
            b"\x02BH\x01",
            b"\x05light",
            b"\x02lx",
            &[1, 3, 0],
            b"\x04Hall",
            &[0, 1],
        ];
        let measured = measured.concat();
        let bus = ControlEvent::Bus {
            owner: [7; 16],
            is_accepted: true,
        };
        let device = NetDevice {
            owner: [7; 16],
            name: "Hall".into(),
            tags: vec![tag(Some("Room"), "Up"), tag(None, "new")],
        };
        let known: [&[u8]; 4] = [
            &[7; 16],
            b"\x04Hall",
            b"\x02\x01\x04Room\x02Up",
            b"\x00\x03new",
        ];
        let known = known.concat();
        let rule = OutputRule {
            runs: true,
            when: RuleWhen::Repeat { on: 300, off: 5 },
            longest: Some(7),
        };
        let events: [(ControlEvent, &[u8]); 17] = [
            (ControlEvent::Active(true), &[0, 1]),
            (ControlEvent::Thing(thing), &[&[1], &named[..]].concat()),
            (
                ControlEvent::Gone(lamp()),
                &[&[2], &[7; 16][..], b"\x04lamp"].concat(),
            ),
            (ControlEvent::Complete, &[3]),
            (ControlEvent::Waiting { id }, &[4, 6]),
            (ControlEvent::Switched { id, on: true }, &[5, 6, 1]),
            (
                ControlEvent::Failed {
                    id,
                    problem: ControlProblem::Refused,
                },
                &[6, 6, 8],
            ),
            (
                ControlEvent::State {
                    data: vec![8, 9],
                    last: true,
                },
                &[7, 2, 8, 9, 1],
            ),
            (ControlEvent::Away, &[8]),
            (
                ControlEvent::Sensor(sensor),
                &[&[9], &measured[..]].concat(),
            ),
            (
                ControlEvent::SensorGone(lamp()),
                &[&[10], &[7; 16][..], b"\x04lamp"].concat(),
            ),
            (bus, &[&[11], &[7; 16][..], &[1]].concat()),
            (ControlEvent::Kept(Ok(())), &[12, 0]),
            (ControlEvent::Device(device), &[&[13], &known[..]].concat()),
            (
                ControlEvent::DeviceGone([7; 16]),
                &[&[14], &[7; 16][..]].concat(),
            ),
            (
                ControlEvent::Rule {
                    output: lamp(),
                    rule: Some(rule),
                    waits: true,
                },
                &[
                    &[15],
                    &[7; 16][..],
                    b"\x04lamp",
                    &[1, 1, 2, 0xAC, 2, 5, 1, 7, 1],
                ]
                .concat(),
            ),
            (ControlEvent::Ruled { id }, &[16, 6]),
        ];
        for (event, bytes) in events {
            let event = FromLeader::Event {
                stream: 5,
                sent: Duration::new(4, 1),
                event,
            };
            check(&event, &[&[0, 5, 4, 1], bytes]);
        }
        check(&FromLeader::Taken { stream: 300 }, &[&[2, 0xAC, 2]]);
        check(&FromLeader::Confirms { stream: 300 }, &[&[3, 0xAC, 2]]);
        let kept = |result| FromLeader::Kept {
            stream: 5,
            states: 300,
            result,
        };
        check(&kept(Ok(())), &[&[4, 5, 0xAC, 2, 0]]);
        let problems = [
            NotKept::Stick,
            NotKept::Unreachable,
            NotKept::Passive,
            NotKept::TooOld,
            NotKept::Unfit,
            NotKept::Busy,
        ];
        for (at, problem) in (0..).zip(problems) {
            check(&kept(Err(problem)), &[&[4, 5, 0xAC, 2, 1, at]]);
        }
        check(&FromLeader::Rules { stream: 5 }, &[&[5, 5]]);
        let ask = |question| FromLeader::Question {
            stream: 5,
            question,
        };
        check(&ask(None), &[&[1, 5, 0]]);
        let question = Question {
            number: 300,
            thing: lamp(),
            device: PublicKey([9; 32]),
            function: "lamp".into(),
            on: true,
        };
        check(
            &ask(Some(question)),
            &[
                &[1, 5, 1, 0xAC, 2],
                &[7; 16],
                b"\x04lamp",
                &[9; 32],
                b"\x04lamp",
                &[1],
            ],
        );
    }

    /// The reasons why something was not switched, in their order.
    #[test]
    fn the_problems_stay_as_they_are() {
        let all = [
            ControlProblem::Unknown,
            ControlProblem::NotAnOutput,
            ControlProblem::NotAllowed,
            ControlProblem::Declined,
            ControlProblem::Unreachable,
            ControlProblem::Unconfirmed,
            ControlProblem::Busy,
            ControlProblem::Passive,
            ControlProblem::Refused,
            ControlProblem::Changed,
            ControlProblem::TooOld,
            ControlProblem::Full,
        ];
        for (at, problem) in (0..).zip(all) {
            check(&problem, &[&[at]]);
        }
        for (at, harm) in (0..).zip([Harm::Unknown, Harm::Harmless, Harm::Possible]) {
            check(&harm, &[&[at]]);
        }
        check(&ThingKind::Output, &[&[0]]);
    }

    #[test]
    fn the_longest_ones_fit_into_a_message() {
        let thing = ThingId {
            owner: [u8::MAX; 16],
            name: "x".repeat(MAX_NAME),
        };
        let stream = u32::MAX;
        let longest = DeviceThing {
            id: thing.clone(),
            kind: ThingKind::Contact,
            // A character can have four bytes.
            about: "\u{1F4A1}".repeat(MAX_SAID),
            harm: Harm::Possible,
            device: "x".repeat(MAX_NAME),
            room: Some("x".repeat(MAX_TAG)),
            on: Some(true),
            measured: Some(Duration::MAX),
            is_reached: true,
            may_switch: true,
        };
        let event = FromLeader::Event {
            stream,
            sent: Duration::MAX,
            event: ControlEvent::Thing(longest),
        };
        let sensor = DeviceSensor {
            id: ThingId {
                owner: [u8::MAX; 16],
                name: "x".repeat(3 + 16),
            },
            part: "x".repeat(16),
            is_certain: true,
            what: "x".repeat(16),
            unit: "x".repeat(8),
            thousandths: Some(i32::MIN),
            measured: Some(Duration::MAX),
            device: "x".repeat(MAX_NAME),
            room: Some("x".repeat(MAX_TAG)),
            is_reached: true,
        };
        let measured = FromLeader::Event {
            stream,
            sent: Duration::MAX,
            event: ControlEvent::Sensor(sensor),
        };
        let long = "x".repeat(MAX_TAG);
        let named = FromLeader::Event {
            stream,
            sent: Duration::MAX,
            event: ControlEvent::Device(NetDevice {
                owner: [u8::MAX; 16],
                name: "x".repeat(MAX_NAME),
                tags: vec![tag(Some(&long), &long); MAX_TAGS],
            }),
        };
        let question = FromLeader::Question {
            stream,
            question: Some(Question {
                number: u32::MAX,
                thing: thing.clone(),
                device: PublicKey([u8::MAX; 32]),
                function: thing.name.clone(),
                on: true,
            }),
        };
        let state = ToLeader::State {
            stream,
            data: vec![u8::MAX; PART],
            last: true,
        };
        let rule = Some(OutputRule {
            runs: true,
            when: RuleWhen::Measured {
                sensor: thing.clone(),
                on: i32::MIN,
                off: i32::MAX,
            },
            longest: Some(u32::MAX),
        });
        let ruled = FromLeader::Event {
            stream,
            sent: Duration::MAX,
            event: ControlEvent::Rule {
                output: thing.clone(),
                rule: rule.clone(),
                waits: true,
            },
        };
        let keep = ToLeader::KeepRule {
            stream,
            id: u32::MAX,
            output: thing.clone(),
            rules: Box::new([rule.clone(), rule]),
        };
        let wish = ToLeader::Wish {
            stream,
            id: u32::MAX,
            thing,
            on: true,
        };
        let kept = FromLeader::Kept {
            stream,
            states: u32::MAX,
            result: Err(NotKept::Busy),
        };
        let lengths = [
            postcard::to_allocvec(&kept),
            postcard::to_allocvec(&event),
            postcard::to_allocvec(&measured),
            postcard::to_allocvec(&named),
            postcard::to_allocvec(&question),
            postcard::to_allocvec(&state),
            postcard::to_allocvec(&wish),
            postcard::to_allocvec(&ruled),
            postcard::to_allocvec(&keep),
        ];
        let lengths = lengths.map(|message| message.unwrap().len());
        assert_eq!(lengths, [13, 306, 184, 600, 111, 709, 53, 124, 172]);
        assert!(lengths.iter().all(|length| *length <= MOST_MESSAGE));
    }

    /// A line that has to keep more than this is closed, see `MOST_WAITING` in
    /// `services/network`.
    #[test]
    fn a_slow_network_has_room_for_everything_at_once() {
        const MOST_WAITING: usize = 128 << 10;
        // The length, what the encryption adds, and what is around the content.
        let sent = |content: usize| 2 + 16 + 4 + content;
        let list_and_copy = 2 * WINDOW * sent(PART);
        let events = usize::from(ON_WAY) * sent(600);
        assert!(list_and_copy + events < MOST_WAITING);
        // To the active manager: one state, what was taken of the events, and the
        // wishes with the answer of a person.
        let state = Follower::MOST_STATE.div_ceil(PART) * sent(709);
        let others = (usize::from(ON_WAY) + 2 * MAX_WISHES) * sent(172);
        assert!(state + others < MOST_WAITING / 2);
        // The same line carries what people at other managers see and want, see `desk`.
        let shown = usize::from(desk::ON_WAY) * sent(MOST_MESSAGE);
        let taken = desk::MOST_ASKED * sent(32);
        assert!(list_and_copy + events + shown + taken < MOST_WAITING);
        let asked = desk::MOST_ASKED * sent(MOST_MESSAGE);
        let heard = usize::from(desk::ON_WAY) * sent(8);
        assert!(state + others + asked + heard < MOST_WAITING / 2);
    }

    #[test]
    fn what_travels_also_fits_on_the_stick() {
        const { assert!(Follower::MOST <= evolos_saved::AUTOMATE.most) };
        const { assert!(evolos_saved::AUTOMATE.most < evolos_saved::AUTOMATE.half) };
    }
}
