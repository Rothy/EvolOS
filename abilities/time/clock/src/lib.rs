//! Knows the time: from the clock of this PC at first, then from several time
//! servers that have to agree.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod packet;

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{
    MADE, TIME_SERVERS, TimeEvent, TimeRequest, TimeServerEvent, TimeServerRequest, TimeSource,
};
use packet::{Answer, Sample};

const BUILT: i64 = MADE as i64;
/// How far apart servers may be, and how wrong the shown time may get before
/// it is corrected.
const TOLERANCE: i64 = 500;
/// Longer than the network keeps a question.
const WAIT: Duration = Duration::from_secs(10);
/// Nobody makes the clock ask more often.
const SHORTEST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(6 * 60 * 60);
/// Added to each pause, so that not all PCs ask at the same moment.
const SPREAD: u64 = 60;
const MILLISECOND: i64 = 1000;

#[derive(Debug)]
pub enum Input {
    /// When this PC started, by its own clock.
    Date(u64),
    ProgramConnected,
    Program(TimeRequest),
    Network(TimeServerEvent),
    NetworkLost,
    /// Time has passed.
    Nothing,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Output {
    Program(TimeEvent),
    Network(TimeServerRequest),
    Log(String),
}

struct Question {
    server: u8,
    mark: u64,
    sample: Option<Sample>,
    is_open: bool,
}

pub struct Clock {
    random: fn() -> u64,
    /// When the steady clock began, in milliseconds since 1970.
    time: Option<(u64, TimeSource)>,
    is_online: bool,
    /// Servers that do not want to be asked.
    refused: [bool; TIME_SERVERS as usize],
    questions: Vec<Question>,
    asked: Option<Duration>,
    /// When to ask again.
    next: Duration,
    pause: Duration,
}

impl Clock {
    pub fn new(random: fn() -> u64) -> Clock {
        Clock {
            random,
            time: None,
            is_online: false,
            refused: Default::default(),
            questions: Vec::new(),
            asked: None,
            next: Duration::ZERO,
            pause: SHORTEST_PAUSE,
        }
    }

    pub fn handle(&mut self, input: Input, now: Duration) -> Vec<Output> {
        let mut outputs = Vec::new();
        match input {
            Input::Date(seconds) => {
                if !matches!(self.time, Some((_, TimeSource::Network))) {
                    self.time = Some((seconds.saturating_mul(1000), TimeSource::Computer));
                    outputs.extend(self.event());
                }
            }
            Input::ProgramConnected => outputs.extend(self.event()),
            Input::Program(TimeRequest::Check) => {
                let earliest = self.asked.map_or(now, |asked| asked + SHORTEST_PAUSE);
                self.next = self.next.min(earliest);
            }
            Input::Network(TimeServerEvent::Online(is_online)) => self.is_online = is_online,
            Input::Network(TimeServerEvent::Answer {
                server,
                sent,
                received,
                packet,
            }) => {
                if received <= now {
                    self.read(server, &packet, sent, received);
                }
            }
            Input::NetworkLost => self.is_online = false,
            Input::Nothing => {}
        }
        if let Some(asked) = self.asked
            && !self.questions.is_empty()
        {
            let is_answered = self.questions.iter().all(|question| !question.is_open);
            if is_answered || now >= asked + WAIT {
                self.judge(now, &mut outputs);
            }
        }
        if self.is_ready() && now >= self.next {
            self.ask(now, &mut outputs);
        }
        outputs
    }

    /// When to call `handle` again, even if nothing happens.
    pub fn deadline(&self) -> Option<Duration> {
        match self.asked {
            Some(asked) if !self.questions.is_empty() => Some(asked + WAIT),
            _ => self.is_ready().then_some(self.next),
        }
    }

    fn event(&self) -> Option<Output> {
        let (started, source) = self.time?;
        Some(Output::Program(TimeEvent::Time { started, source }))
    }

    /// A single server could not be compared with another one.
    fn is_ready(&self) -> bool {
        let willing = self.refused.iter().filter(|refused| !**refused).count();
        self.is_online && self.questions.is_empty() && willing > 1
    }

    fn ask(&mut self, now: Duration, outputs: &mut Vec<Output>) {
        self.asked = Some(now);
        for server in (0..TIME_SERVERS).filter(|server| !self.refused[usize::from(*server)]) {
            let mark = (self.random)();
            self.questions.push(Question {
                server,
                mark,
                sample: None,
                is_open: true,
            });
            outputs.push(Output::Network(TimeServerRequest::Ask {
                server,
                packet: packet::question(mark),
            }));
        }
    }

    fn read(&mut self, server: u8, packet: &[u8], sent: Duration, received: Duration) {
        let mut questions = self.questions.iter_mut();
        let Some(question) = questions.find(|question| question.server == server) else {
            return;
        };
        if !question.is_open || self.asked.is_none_or(|asked| sent < asked) {
            return;
        }
        match packet::read(packet, question.mark, sent, received, BUILT) {
            Some(Answer::Time(sample)) => question.sample = Some(sample),
            Some(Answer::Refusal) => self.refused[usize::from(server)] = true,
            None => return,
        }
        question.is_open = false;
    }

    fn judge(&mut self, now: Duration, outputs: &mut Vec<Output>) {
        let samples: Vec<Sample> = self
            .questions
            .drain(..)
            .filter_map(|question| question.sample)
            .collect();
        let spread = Duration::from_secs((self.random)() % SPREAD);
        let uptime = now.as_micros() as i64;
        let agreed = agreement(&samples)
            .filter(|(sample, _)| sample.started + uptime >= BUILT * 1000 * MILLISECOND);
        let Some((sample, count)) = agreed else {
            self.next = now + self.pause + spread;
            self.pause = (self.pause * 2).min(LONGEST_PAUSE);
            let answers = samples.len();
            return outputs.push(Output::Log(format!(
                "no time from the network: {answers} usable answers"
            )));
        };
        self.next = now + LONGEST_PAUSE + spread;
        self.pause = SHORTEST_PAUSE;
        let started = (sample.started / MILLISECOND).max(0);
        let error = self
            .time
            .map(|(old, _)| i64::try_from(old).unwrap_or(i64::MAX) - started);
        let is_same = self
            .time
            .is_some_and(|(_, source)| source == TimeSource::Network)
            && error.is_some_and(|error| error.abs() < TOLERANCE);
        if is_same {
            return;
        }
        self.time = Some((started as u64, TimeSource::Network));
        outputs.extend(self.event());
        let correction = match error {
            Some(error) => format!(", corrected by {} ms", -error),
            None => String::new(),
        };
        outputs.push(Output::Log(format!(
            "time from the network: started at {started} ms, {count} servers agree{correction}"
        )));
    }
}

/// The best of the answers that agree, and how many they are. More than half
/// of all have to, and at least two.
fn agreement(samples: &[Sample]) -> Option<(Sample, usize)> {
    let groups = samples.iter().map(|first| {
        let end = first.started + TOLERANCE * MILLISECOND;
        let group = samples
            .iter()
            .filter(move |sample| (first.started..=end).contains(&sample.started));
        (
            group.clone().min_by_key(|sample| sample.delay),
            group.count(),
        )
    });
    let (best, count) = groups.max_by_key(|(_, count)| *count)?;
    (count >= 2 && 2 * count > samples.len()).then_some((*best?, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use packet::tests::answer;

    /// The real start of the PC, in milliseconds.
    const STARTED: i64 = (BUILT + 5_000) * 1000;

    std::thread_local! {
        // Clippy overlooks the `const` where the source of `std` is installed.
        #[allow(clippy::missing_const_for_thread_local)]
        static RANDOM: Cell<u64> = const { Cell::new(1) };
    }

    fn random() -> u64 {
        RANDOM.replace(RANDOM.get().wrapping_mul(6_364_136_223_846_793_005) + 1)
    }

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Plays all servers. Each gives the time with an error in milliseconds.
    struct World {
        clock: Clock,
        now: Duration,
        errors: [Option<i64>; 4],
        /// When which server was asked.
        asked: Vec<(Duration, u8)>,
        /// What the program and the log got.
        said: Vec<Output>,
    }

    impl World {
        fn new(errors: [Option<i64>; 4]) -> World {
            World {
                clock: Clock::new(random),
                now: seconds(3),
                errors,
                asked: Vec::new(),
                said: Vec::new(),
            }
        }

        fn online(errors: [Option<i64>; 4]) -> World {
            let mut world = World::new(errors);
            world.give(Input::Network(TimeServerEvent::Online(true)));
            world
        }

        fn give(&mut self, input: Input) {
            for output in self.clock.handle(input, self.now) {
                match output {
                    Output::Network(TimeServerRequest::Ask { server, packet }) => {
                        self.asked.push((self.now, server));
                        self.serve(server, &packet);
                    }
                    other => self.said.push(other),
                }
            }
        }

        fn serve(&mut self, server: u8, question: &[u8]) {
            let Some(error) = self.errors[usize::from(server)] else {
                return;
            };
            let sent = self.now;
            let time = (STARTED + error) * 1000 + sent.as_micros() as i64 + 10_000;
            self.now += Duration::from_millis(20);
            self.give(Input::Network(TimeServerEvent::Answer {
                server,
                sent,
                received: self.now,
                packet: answer(question, time, time),
            }));
        }

        fn pass(&mut self, time: Duration) {
            let end = self.now + time;
            while let Some(deadline) = self.clock.deadline().filter(|time| *time <= end) {
                self.now = self.now.max(deadline);
                self.give(Input::Nothing);
            }
            self.now = self.now.max(end);
            self.give(Input::Nothing);
        }

        /// Everything the program heard, as start and source.
        fn times(&mut self) -> Vec<(i64, TimeSource)> {
            let said = std::mem::take(&mut self.said).into_iter();
            said.filter_map(|output| match output {
                Output::Program(TimeEvent::Time { started, source }) => {
                    Some((started as i64 - STARTED, source))
                }
                _ => None,
            })
            .collect()
        }

        fn rounds(&self) -> usize {
            self.asked.iter().filter(|(_, server)| *server == 0).count()
        }
    }

    const GOOD: [Option<i64>; 4] = [Some(0); 4];

    #[test]
    fn the_clock_of_the_pc_comes_first_and_the_network_corrects_it() {
        let mut world = World::new(GOOD);
        assert_eq!(world.clock.deadline(), None);
        world.give(Input::ProgramConnected);
        assert_eq!(world.times(), [], "nothing is known yet");
        world.give(Input::Date((STARTED / 1000) as u64 + 7200));
        assert_eq!(world.times(), [(7_200_000, TimeSource::Computer)]);
        world.give(Input::Network(TimeServerEvent::Online(true)));
        assert!(world.said.iter().any(
            |output| matches!(output, Output::Log(text) if text.contains("4 servers agree")
                && text.contains("corrected by -7200000 ms"))
        ));
        assert_eq!(world.times(), [(0, TimeSource::Network)]);
        world.give(Input::Date(1));
        assert_eq!(world.times(), [], "the network knows better");
        world.give(Input::ProgramConnected);
        assert_eq!(world.times(), [(0, TimeSource::Network)]);
    }

    #[test]
    fn it_works_without_a_clock_in_the_pc() {
        assert_eq!(World::online(GOOD).times(), [(0, TimeSource::Network)]);
    }

    #[test]
    fn two_servers_have_to_agree() {
        for (errors, expected) in [
            ([Some(0), Some(100), None, None], true),
            ([None, Some(-200), None, Some(200)], true),
            ([Some(0), None, None, None], false),
            ([None; 4], false),
            ([Some(0), Some(501), None, None], false),
            ([Some(0), Some(3_600_000), None, None], false),
            // One liar changes nothing, however far it is off.
            ([Some(0), Some(3_600_000), Some(10), None], true),
            ([Some(-90_000), Some(0), Some(0), Some(0)], true),
            // Two against two: nobody knows who is right.
            ([Some(0), Some(0), Some(60_000), Some(60_000)], false),
            ([Some(0), Some(60_000), Some(120_000), Some(180_000)], false),
            // Two liars that do not agree with each other.
            ([Some(0), Some(60_000), Some(0), Some(-60_000)], false),
        ] {
            let mut world = World::online(errors);
            world.pass(WAIT);
            let times = world.times();
            assert_eq!(times.len(), usize::from(expected), "{errors:?}");
            assert!(times.iter().all(|(error, _)| error.abs() <= 200));
        }
    }

    #[test]
    fn the_nearest_server_is_the_most_exact() {
        let sample = |started, delay| Sample { started, delay };
        let far = sample(1_000_000, 300_000);
        let near = sample(1_100_000, 20_000);
        let liar = sample(9_000_000, 1);
        assert_eq!(agreement(&[far, near, liar]), Some((near, 2)));
        assert_eq!(agreement(&[]), None);
        assert_eq!(agreement(&[near]), None);
    }

    #[test]
    fn a_time_before_this_version_is_refused() {
        let long_ago = -10 * 365 * 24 * 3600 * 1000;
        let mut world = World::new([Some(long_ago); 4]);
        world.give(Input::Date(7));
        world.times();
        world.give(Input::Network(TimeServerEvent::Online(true)));
        world.pass(WAIT);
        assert_eq!(world.times(), []);
        let mut world = World::online([Some(-5_000_000 + 20_000); 4]);
        assert_eq!(
            world.times().len(),
            1,
            "the PC started before, but runs since"
        );
    }

    #[test]
    fn small_corrections_later_stay_invisible() {
        let mut world = World::online(GOOD);
        world.times();
        world.errors = [Some(499); 4];
        world.pass(LONGEST_PAUSE + seconds(120));
        assert_eq!(world.rounds(), 2);
        assert_eq!(world.said, []);
        world.errors = [Some(-700); 4];
        world.pass(LONGEST_PAUSE + seconds(120));
        assert_eq!(world.times(), [(-700, TimeSource::Network)]);
    }

    #[test]
    fn failures_later_keep_the_time() {
        let mut world = World::online(GOOD);
        world.times();
        world.errors = [Some(0), Some(90_000), None, None];
        world.pass(LONGEST_PAUSE * 4);
        assert_eq!(world.times(), []);
        world.give(Input::ProgramConnected);
        assert_eq!(world.times(), [(0, TimeSource::Network)]);
    }

    #[test]
    fn it_asks_less_and_less_often() {
        let mut world = World::online([None; 4]);
        world.pass(seconds(24 * 3600));
        let times: Vec<_> = world
            .asked
            .iter()
            .step_by(4)
            .map(|(time, _)| *time)
            .collect();
        let pauses: Vec<_> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(pauses[0] >= SHORTEST_PAUSE);
        let limit = WAIT + seconds(SPREAD);
        for pair in pauses.windows(2) {
            assert!(
                pair[1] + limit >= (pair[0] - limit.min(pair[0])) * 2 || pair[1] >= LONGEST_PAUSE
            );
        }
        assert!((8..=12).contains(&times.len()), "{}", times.len());
        let mut world = World::online(GOOD);
        world.pass(seconds(24 * 3600));
        assert_eq!(world.rounds(), 4, "about every six hours");
    }

    #[test]
    fn nobody_can_make_it_ask_more_than_once_a_minute() {
        let mut world = World::online(GOOD);
        for _ in 0..36_000 {
            world.give(Input::Program(TimeRequest::Check));
            world.pass(Duration::from_millis(100));
        }
        assert!((55..=61).contains(&world.rounds()), "{}", world.rounds());

        let mut world = World::online([None; 4]);
        world.pass(WAIT);
        let rounds = world.rounds();
        for index in 0..10_000 {
            world.give(Input::Network(TimeServerEvent::Online(index % 2 == 0)));
        }
        world.give(Input::NetworkLost);
        assert_eq!(world.rounds(), rounds);
    }

    #[test]
    fn a_check_without_a_network_waits_for_it() {
        let mut world = World::new(GOOD);
        world.give(Input::Program(TimeRequest::Check));
        world.pass(seconds(100));
        assert_eq!(world.rounds(), 0);
        world.give(Input::Network(TimeServerEvent::Online(true)));
        assert_eq!(world.rounds(), 1);
    }

    #[test]
    fn every_question_has_its_own_mark() {
        let mut clock = Clock::new(random);
        let outputs = clock.handle(
            Input::Network(TimeServerEvent::Online(true)),
            Duration::ZERO,
        );
        let mut marks: Vec<_> = outputs
            .iter()
            .map(|output| match output {
                Output::Network(TimeServerRequest::Ask { packet, .. }) => packet[40..].to_vec(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(marks.len(), 4);
        marks.sort();
        marks.dedup();
        assert_eq!(marks.len(), 4);
    }

    /// Online with four open questions, whose packets are returned.
    fn waiting() -> (Clock, Vec<Vec<u8>>) {
        let mut clock = Clock::new(random);
        let outputs = clock.handle(Input::Network(TimeServerEvent::Online(true)), seconds(1));
        let packets = outputs.into_iter().map(|output| match output {
            Output::Network(TimeServerRequest::Ask { packet, .. }) => packet,
            other => panic!("{other:?}"),
        });
        (clock, packets.collect())
    }

    fn reply(server: u8, packet: Vec<u8>) -> Input {
        Input::Network(TimeServerEvent::Answer {
            server,
            sent: seconds(1),
            received: seconds(1),
            packet,
        })
    }

    #[test]
    fn no_server_can_answer_for_another_or_twice() {
        let (mut clock, questions) = waiting();
        let time = (STARTED + 1000) * 1000;
        let good = answer(&questions[0], time, time);
        for server in 0..=255 {
            clock.handle(reply(server, good.clone()), seconds(1));
            clock.handle(reply(server, good.clone()), seconds(1));
        }
        let outputs = clock.handle(Input::Nothing, seconds(1) + WAIT);
        assert!(
            !outputs
                .iter()
                .any(|output| matches!(output, Output::Program(_)))
        );
    }

    #[test]
    fn answers_after_the_end_are_ignored() {
        let (mut clock, questions) = waiting();
        clock.handle(Input::Nothing, seconds(1) + WAIT);
        let time = (STARTED + 1000) * 1000;
        for (server, question) in (0..).zip(&questions) {
            let late = reply(server, answer(question, time, time));
            assert_eq!(clock.handle(late, seconds(12)), []);
        }
        clock.handle(Input::Nothing, seconds(200));
        for (server, question) in (0..).zip(&questions) {
            let old = reply(server, answer(question, time, time));
            assert_eq!(clock.handle(old, seconds(200)), []);
        }
    }

    #[test]
    fn a_wrong_answer_does_not_take_the_place_of_the_right_one() {
        let (mut clock, questions) = waiting();
        let time = (STARTED + 1000) * 1000;
        let mut outputs = Vec::new();
        for (server, question) in (0..).zip(&questions) {
            clock.handle(reply(server, vec![0; 48]), seconds(1));
            clock.handle(reply(server, vec![0xFF; 100_000]), seconds(1));
            outputs = clock.handle(reply(server, answer(question, time, time)), seconds(1));
        }
        let expected = TimeEvent::Time {
            started: STARTED as u64,
            source: TimeSource::Network,
        };
        assert_eq!(outputs[0], Output::Program(expected));
    }

    #[test]
    fn a_server_that_refuses_is_left_alone() {
        let (mut clock, questions) = waiting();
        for (server, question) in (0..3).zip(&questions) {
            let mut packet = answer(question, 0, 0);
            packet[1] = 0;
            packet[12..16].copy_from_slice([b"DENY", b"RATE", b"INIT"][usize::from(server)]);
            clock.handle(reply(server, packet), seconds(1));
        }
        clock.handle(Input::Nothing, seconds(1) + WAIT);
        let outputs = clock.handle(Input::Nothing, seconds(1000));
        let asked: Vec<_> = outputs
            .iter()
            .map(|output| match output {
                Output::Network(TimeServerRequest::Ask { server, .. }) => *server,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(asked, [2, 3]);
        clock.refused[2] = true;
        clock.handle(Input::Nothing, seconds(1000) + WAIT);
        assert_eq!(clock.deadline(), None, "one server alone proves nothing");
        assert_eq!(clock.handle(Input::Nothing, seconds(1_000_000)), []);
    }

    #[test]
    fn strange_numbers_do_no_harm() {
        let mut clock = Clock::new(random);
        for seconds in [0, u64::MAX, 1 << 63] {
            assert_eq!(clock.handle(Input::Date(seconds), Duration::ZERO).len(), 1);
        }
        let (mut clock, questions) = waiting();
        let good = answer(&questions[0], STARTED * 1000, STARTED * 1000);
        for (sent, received) in [
            (Duration::MAX, Duration::MAX),
            (Duration::ZERO, Duration::MAX),
            (Duration::ZERO, seconds(1)),
            (seconds(1), seconds(2)),
            (seconds(1), Duration::ZERO),
        ] {
            let input = Input::Network(TimeServerEvent::Answer {
                server: 0,
                sent,
                received,
                packet: good.clone(),
            });
            clock.handle(input, seconds(1));
            assert!(clock.questions[0].is_open, "{sent:?} {received:?}");
        }
        clock.handle(Input::Date(9_223_372_036_854_776), seconds(1));
        for (server, question) in (0..).zip(&questions) {
            let packet = answer(question, STARTED * 1000, STARTED * 1000);
            clock.handle(reply(server, packet), seconds(1));
        }
        assert!(matches!(clock.time, Some((_, TimeSource::Network))));
    }
}
