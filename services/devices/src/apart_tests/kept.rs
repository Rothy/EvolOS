//! What Automation hears about each state that it wants to be kept. The harness checks
//! each yes against the sticks.

use super::{alone::Alone, *};
use crate::{
    apart::{FromLeader, ToLeader},
    managers_tests::StickState,
};
use evolos_protocol::{Choice, PcOrder, RemoteChoice, RemoteRefusal};

const YES: Result<(), NotKept> = Ok(());
const NOBODY: [Result<(), NotKept>; 0] = [];

impl Apart {
    fn set_stick(&mut self, at: usize, state: StickState) {
        self.home.pcs[at].stick.state = state;
        self.settle();
    }

    fn writes(&self, at: usize) -> usize {
        self.home.pcs[at].stick.writes
    }

    /// Those that came since the last time.
    fn answers(&mut self, at: usize) -> Vec<Result<(), NotKept>> {
        let mind = &mut self.minds[at];
        let count = mind.answers.len();
        mind.wanted.drain(..count);
        core::mem::take(&mut mind.answers)
    }

    /// As a person sees it: a no is sent again until there is a yes. Returns how often.
    fn write_until_kept(&mut self, at: usize, state: &[u8]) -> usize {
        for times in 1..100 {
            self.write(at, state);
            self.pass(1);
            for _ in 0..40 {
                if self.minds[at].answers.is_empty() {
                    self.pass(1);
                }
            }
            match self.answers(at)[..] {
                [Ok(())] => return times,
                [Err(_)] => self.pass(3),
                ref all => panic!("{all:?}"),
            }
        }
        panic!("it is never kept");
    }
}

/// Automation runs with the devices, or on another EvolOS.
fn both() -> [(Apart, usize); 2] {
    [(Apart::new(2, 1), 0), (Apart::separated(2, 1), 1)]
}

#[test]
fn each_one_gets_its_answer_once_the_stick_has_it() {
    for (mut apart, at) in both() {
        apart.set_stick(0, StickState::Silent);
        for state in [b"one", b"two", b"two", b"six"] {
            apart.keep(at, state);
            apart.settle();
        }
        apart.pass(30);
        assert_eq!(apart.answers(at), NOBODY, "{at}");
        let before = apart.writes(0);
        apart.set_stick(0, StickState::Works);
        assert_eq!(apart.answers(at), [YES; 4], "{at}");
        assert_eq!(apart.writes(0), before + 1);
        // What is there already needs no write.
        apart.keep(at, b"six");
        apart.settle();
        assert_eq!(
            (apart.answers(at), apart.writes(0)),
            (vec![YES], before + 1)
        );
        // The first one is on the stick before the second one is.
        apart.pass(20);
        apart.keep(at, b"first");
        apart.settle();
        apart.keep(at, b"second");
        apart.settle();
        assert_eq!(apart.answers(at), [YES], "{at}");
        apart.pass(11);
        assert_eq!(apart.answers(at), [YES], "{at}");
    }
}

#[test]
fn what_a_person_wrote_does_not_wait() {
    for (mut apart, at) in both() {
        apart.pass(60);
        for state in [&b"own notes"[..], &[7; 2000]] {
            apart.keep(at, &[state, b"before"].concat());
            // The other one says that it has arrived, and the way there is free again.
            apart.settle();
            apart.write(at, state);
            apart.pass(2);
            assert_eq!(unwritten(&apart.on_stick(0)), state, "{at}");
            assert_eq!(apart.answers(at), [YES; 2]);
        }
    }
}

/// The storage says no after a few seconds and goes on trying.
#[test]
fn a_stick_that_works_again_later_leads_to_no_wrong_and_no_second_answer() {
    for (mut apart, at) in both() {
        apart.set_stick(0, StickState::Fails);
        apart.write(at, b"notes");
        apart.pass(3);
        assert_eq!(apart.answers(at), [Err(NotKept::Stick)], "{at}");
        apart.pass(30);
        let before = apart.writes(0);
        apart.set_stick(0, StickState::Works);
        apart.pass(3);
        assert_eq!(apart.answers(at), NOBODY);
        assert_eq!(apart.writes(0), before + 1);
        apart.write(at, b"notes");
        apart.pass(3);
        assert_eq!(apart.answers(at), [YES]);
        assert_eq!(apart.writes(0), before + 1, "the same one is no work");
    }
}

#[test]
fn a_new_storage_or_automation_leaves_nothing_wrong() {
    let mut apart = Apart::new(1, 1);
    apart.set_stick(0, StickState::Silent);
    apart.keep(0, b"notes");
    apart.settle();
    // The storage starts again before that was on the stick.
    let old = apart.home.pcs[0].stick.written.clone();
    apart.home.pcs[0].stick = Default::default();
    apart.home.pcs[0].stick.written = old.clone();
    apart.center(0).storage_connected();
    let list = apart.center(0).devices.save();
    apart.center(0).loaded(&list, true).unwrap();
    assert_eq!(apart.center(0).automation_loaded(&old, true), Ok(false));
    apart.settle();
    assert_eq!(apart.answers(0), [YES]);
    // The next Automation hears nothing of the states of the last one.
    apart.set_stick(0, StickState::Silent);
    apart.write(0, b"of the last one");
    apart.start(0);
    apart.set_stick(0, StickState::Works);
    apart.pass(20);
    assert_eq!(apart.answers(0), NOBODY);
    apart.keep(0, b"next");
    apart.settle();
    assert_eq!(apart.answers(0), [YES]);
}

/// Also after the stick has it and before the answer.
#[test]
fn a_line_that_breaks_at_any_moment_costs_only_one_more_try() {
    let mut again = 0;
    for from in [0, 1] {
        let mut last = 0;
        for count in 0..100 {
            let mut apart = Apart::separated(2, 1);
            let before = apart.writes(0);
            apart.home.breaks = Some((from, count));
            let times = apart.write_until_kept(1, &[7; 1000]);
            assert!(times <= 3, "{from} {count}: {times}");
            assert_eq!(unwritten(&apart.on_stick(0)), [7; 1000]);
            assert_eq!(apart.writes(0), before + 1, "{from} {count}");
            again += usize::from(times > 1);
            last = count;
            if apart.home.breaks.is_some() {
                break;
            }
        }
        assert!((3..99).contains(&last), "{last}");
    }
    assert!(again >= 3, "{again}");
}

#[test]
fn whatever_moves_each_one_gets_one_answer() {
    type Move = fn(&mut Apart);
    let moves: [Move; 6] = [
        |apart| apart.run_on(0, 0),
        |apart| apart.run_on(0, 1),
        |apart| apart.run_on(0, 2),
        |apart| {
            let attic = apart.home.own_key(2);
            apart.ask(0, DevicesRequest::ChangeActive(attic));
        },
        |apart| {
            let kitchen = apart.home.own_key(1);
            apart.ask(0, DevicesRequest::ChangeActive(kitchen));
        },
        |apart| {
            apart.home.switch_off(0);
            apart.pass(20);
            apart.ask(1, DevicesRequest::TakeOver);
        },
    ];
    for state in [StickState::Works, StickState::Fails, StickState::Silent] {
        for (number, go) in moves.iter().enumerate() {
            for at in [0, 1] {
                let mut apart = match at {
                    0 => Apart::new(3, 1),
                    _ => Apart::separated(3, 1),
                };
                apart.set_stick(0, state);
                apart.keep(at, b"first");
                apart.settle();
                apart.keep(at, b"second");
                go(&mut apart);
                apart.pass(30);
                if at == 0 && number == 5 {
                    continue; // It was switched off with everything in it.
                }
                let count = apart.answers(at).len();
                let is_waiting =
                    state == StickState::Silent && !apart.center(0).devices.is_passive();
                match is_waiting {
                    // As long as the storage says nothing, and it is the same visit.
                    true => assert!(count <= 2),
                    false => assert_eq!(count, 2, "{state:?} {number} {at}"),
                }
                apart.set_stick(0, StickState::Works);
                apart.pass(30);
                let count = count + apart.answers(at).len();
                assert_eq!(count, 2, "{state:?} {number} {at}");
            }
        }
    }
}

#[test]
fn automation_that_moves_away_still_hears_what_became_of_its_last_state() {
    let mut apart = Apart::new(2, 1);
    apart.set_stick(0, StickState::Silent);
    apart.keep(0, b"first");
    apart.settle();
    apart.keep(0, b"second");
    apart.run_on(0, 1);
    assert_eq!(apart.active_minds(), [1]);
    assert_eq!(apart.answers(0), NOBODY);
    apart.set_stick(0, StickState::Works);
    assert_eq!(apart.answers(0), [YES; 2]);
    // It has no say any more.
    apart.keep(0, b"nobody asked");
    apart.settle();
    assert_eq!(apart.answers(0), [Err(NotKept::Passive)]);
}

#[test]
fn a_planned_change_waits_for_the_stick_but_not_for_long() {
    for (mut apart, at) in both() {
        // The stick is ready after two seconds.
        apart.set_stick(0, StickState::Silent);
        apart.keep(at, b"first");
        apart.settle();
        apart.keep(at, b"last");
        let kitchen = apart.home.own_key(1);
        apart.ask(0, DevicesRequest::ChangeActive(kitchen));
        apart.pass(2);
        assert!(apart.center(0).devices.seat().is_paused(), "{at}");
        // A later one does not make it longer.
        apart.keep(at, b"even later");
        apart.set_stick(0, StickState::Works);
        assert_eq!(apart.answers(at)[..2], [YES; 2], "{at}");
        apart.pass(2);
        assert_eq!(apart.active_minds(), [1], "{at}");
        assert_eq!(apart.minds[1].state.as_deref(), Some(&b"even later"[..]));
    }
    // A storage that hangs, and an Automation that wants more all the time.
    for state in [StickState::Silent, StickState::Works] {
        let mut apart = Apart::new(2, 1);
        apart.set_stick(0, state);
        apart.write(0, b"first");
        apart.settle();
        let kitchen = apart.home.own_key(1);
        apart.ask(0, DevicesRequest::ChangeActive(kitchen));
        let mut quarters = 0_u8;
        while apart.center(0).devices.seat().is_paused() {
            apart.write(0, &[quarters]);
            apart.home.now += STEP;
            apart.settle();
            quarters += 1;
            assert!(quarters <= 22, "{state:?}");
        }
        assert_eq!(apart.active_minds(), [1]);
        assert!(!apart.center(0).devices.is_keeping);
    }
}

/// It gets no more copies, so what comes now would only be on the stick here.
#[test]
fn nobody_hears_a_yes_for_what_the_next_active_manager_does_not_get() {
    for is_cut in [false, true] {
        let mut apart = Apart::new(2, 1);
        // So it takes a while.
        apart.set_stick(1, StickState::Silent);
        apart.write(0, b"before");
        apart.pass(3);
        assert_eq!(apart.answers(0), [YES]);
        let kitchen = apart.home.own_key(1);
        apart.ask(0, DevicesRequest::ChangeActive(kitchen));
        apart.pass(1);
        apart.write(0, b"rule");
        apart.pass(1);
        assert_eq!(apart.answers(0), NOBODY);
        let now = apart.home.now;
        let deadline = apart.center(0).deadline(now);
        assert!(deadline.is_none_or(|at| at > now), "it would never sleep");
        if is_cut {
            // The devices stay here, and so does what came in between.
            let line = *apart.home.pcs[0].lines.keys().next().unwrap();
            apart.home.cut(0, line);
        }
        apart.set_stick(1, StickState::Works);
        apart.pass(15);
        let (answer, active, state) = match is_cut {
            true => (YES, 0, b"rule".to_vec()),
            false => (Err(NotKept::Unreachable), 1, b"before".to_vec()),
        };
        assert_eq!(apart.answers(0), [answer], "{is_cut}");
        assert_eq!(apart.active_minds(), [active]);
        for at in [0, 1] {
            assert_eq!(unwritten(&apart.on_stick(at)), state, "{is_cut} {at}");
        }
    }
}

/// It would come back with an older state if its power was cut, and all others would take
/// that.
#[test]
fn the_next_active_manager_waits_for_its_own_stick_but_not_for_long() {
    for (mut apart, at) in both() {
        apart.write(at, b"before");
        apart.pass(12);
        apart.set_stick(1, StickState::Silent);
        apart.write(at, b"rule");
        apart.pass(3);
        assert_eq!(apart.answers(at), [YES; 2]);
        let kitchen = apart.home.own_key(1);
        apart.ask(0, DevicesRequest::ChangeActive(kitchen));
        apart.pass(3);
        assert!(apart.center(1).devices.is_passive(), "{at}");
        apart.set_stick(1, StickState::Works);
        assert!(!apart.center(1).devices.is_passive(), "{at}");
        assert_eq!(unwritten(&apart.on_stick(1)), b"rule");
        let record = apart.home.pcs[1].stick.written.clone();
        let list = apart.center(1).devices.save();
        apart.home.switch_off(1);
        apart.home.switch_on_from(1, &list, &record);
        apart.start(1);
        apart.pass(30);
        assert_eq!(apart.active_minds(), [1]);
        assert_eq!([0, 1].map(|at| apart.kept(at)), [b"rule", b"rule"]);
    }
    // One that is slow for longer or takes nothing keeps nobody from changing it.
    for (state, seconds) in [(StickState::Silent, 6), (StickState::Fails, 1)] {
        let mut apart = Apart::new(2, 1);
        apart.set_stick(1, state);
        apart.write(0, b"rule");
        apart.pass(3);
        let kitchen = apart.home.own_key(1);
        apart.ask(0, DevicesRequest::ChangeActive(kitchen));
        apart.pass(seconds);
        assert_eq!(apart.active_minds(), [1], "{state:?}");
        assert_eq!(apart.minds[1].state.as_deref(), Some(&b"rule"[..]));
    }
}

/// It says in a moment that it is the active one, and the other one waits for that.
#[test]
fn nobody_restarts_the_next_active_manager_while_it_waits_for_its_stick() {
    let mut apart = Apart::new(2, 1);
    let always = RemoteChoice::new(Choice::Never, Choice::Always);
    apart.ask(1, DevicesRequest::AllowRemote(always));
    apart.pass(12);
    apart.set_stick(1, StickState::Silent);
    apart.write(0, b"rule");
    apart.pass(3);
    let to = apart.home.own_key(1);
    let order = PcOrder::Restart;
    apart.ask(0, DevicesRequest::ChangeActive(to));
    apart.pass(1);
    for result in [Err(RemoteRefusal::NotNow), Ok(())] {
        let is_waiting = apart.center(1).devices.is_passive();
        assert_eq!(is_waiting, result.is_err());
        apart.ask(0, DevicesRequest::OrderPc { to, order });
        apart.pass(1);
        let answer = DevicesEvent::Ordered { to, order, result };
        assert!(apart.home.pcs[0].events.contains(&answer), "{answer:?}");
        apart.set_stick(1, StickState::Works);
        apart.pass(1);
    }
}

/// Nobody can know whether it was sent before or after the word that something moved. So
/// the count goes on, or an answer would be taken for the one of the next state.
#[test]
fn a_state_that_crosses_a_move_still_gets_its_one_answer() {
    let mut apart = Apart::new(2, 1);
    apart.pass(12);
    apart.minds[1].is_stuck = true;
    let kitchen = apart.home.own_key(1);
    apart.run_on(0, 1);
    apart.ask(0, DevicesRequest::ChangeActive(kitchen));
    apart.pass(5);
    apart.set_stick(1, StickState::Silent);
    // It has read nothing since then.
    apart.keep(1, b"one");
    apart.settle();
    apart.minds[1].is_stuck = false;
    apart.settle();
    assert!(apart.minds[1].heard.contains(&ControlEvent::Away));
    apart.keep(1, b"two");
    apart.pass(1);
    assert_eq!(apart.answers(1), NOBODY);
    apart.set_stick(1, StickState::Works);
    apart.pass(12);
    assert_eq!(apart.answers(1), [YES; 2]);
}

/// Automation that has not read yet what the stick had only later.
#[test]
fn a_state_that_crosses_one_of_a_newer_version_does_not_replace_it() {
    let foreign = [&[1, 0, 0][..], &[2, STATE_FORM + 1, 9]].concat();
    let mut home = Home::with_pcs_and_things(1, 1, true);
    home.switch_off(0);
    let list = home.pcs[0].center.devices.save();
    home.switch_on_without_record(0);
    let minds = vec![Mind::default()];
    let mut apart = Apart { home, minds };
    apart.start(0);
    apart.settle();
    // The stick is ready now.
    apart.home.pcs[0].stick.written = foreign.clone();
    apart.center(0).storage_connected();
    assert_eq!(apart.center(0).loaded(&list, true), Ok(false));
    assert_eq!(apart.center(0).automation_loaded(&foreign, true), Ok(true));
    apart.write(0, b"notes");
    apart.pass(20);
    assert_eq!(apart.answers(0), [Err(NotKept::Unfit)]);
    assert_eq!(apart.home.pcs[0].stick.written, foreign);
    apart.ask(0, DevicesRequest::StartAutomationOver);
    apart.write(0, b"notes");
    apart.pass(20);
    assert_eq!(apart.answers(0), [YES]);
}

#[test]
fn what_cannot_be_kept_is_said_at_once() {
    for (mut apart, at) in both() {
        let long = vec![STATE_FORM; Follower::MOST_STATE + 1];
        for state in [&long[..], &[0, 7], &[STATE_FORM + 1]] {
            for (number, part) in (1..).zip(state.chunks(MAX_TEXT)) {
                let keep = ControlRequest::Keep {
                    data: part.into(),
                    last: number == state.len().div_ceil(MAX_TEXT),
                    at_once: true,
                };
                apart.tell(at, keep);
            }
            apart.settle();
            assert_eq!(apart.answers(at), [Err(NotKept::Unfit)]);
        }
        assert_eq!(apart.kept(0), b"");
        for form in OLDEST_STATE_FORM..=STATE_FORM {
            let keep = ControlRequest::Keep {
                data: vec![form, 7],
                last: true,
                at_once: false,
            };
            apart.tell(at, keep);
            apart.pass(11);
            assert_eq!(apart.answers(at), [YES]);
        }
    }
    // The EvolOS with the devices is gone, and there is no word from it.
    let mut apart = Apart::separated(2, 1);
    apart.home.switch_off(0);
    apart.pass(60);
    apart.keep(1, b"notes");
    apart.settle();
    assert_eq!(apart.answers(1), [Err(NotKept::Unreachable)]);
    // It is not lost.
    apart.home.switch_on(0);
    apart.start(0);
    apart.pass(60);
    assert_eq!(apart.kept(0), b"notes");
}

#[test]
fn without_a_record_nobody_hears_a_yes() {
    let mut home = Home::with_pcs_and_things(1, 1, true);
    home.switch_off(0);
    home.switch_on_without_record(0);
    let minds = vec![Mind::default()];
    let mut apart = Apart { home, minds };
    apart.start(0);
    apart.write(0, b"notes");
    apart.pass(3);
    assert_eq!(apart.answers(0), [Err(NotKept::Stick)]);
}

/// Six in a row, and then no more than all others get.
#[test]
fn a_flood_of_what_a_person_wrote_does_not_wear_out_the_stick() {
    for (mut apart, at) in both() {
        apart.pass(120);
        let lines = apart.home.pcs[0].lines.keys().copied().collect::<Vec<_>>();
        let before = apart.writes(0);
        for second in 0..60 {
            for number in 0..20 {
                apart.write(at, &[second, number]);
                apart.settle();
            }
            if second == 30 {
                // The list goes on.
                let device = apart.home.things[0].0.key();
                let name = "Desk".into();
                apart.ask(0, DevicesRequest::Rename { device, name });
                assert_eq!(apart.home.names(1)[0].1, "Desk");
            }
            apart.pass(1);
        }
        let count = apart.writes(0) - before;
        assert!((10..=13).contains(&count), "{at}: {count}");
        apart.pass(20);
        assert_eq!(apart.answers(at).len(), 1200, "each one has an answer");
        assert_eq!(apart.kept(0), [59, 19]);
        let now = apart.home.pcs[0].lines.keys().copied().collect::<Vec<_>>();
        assert_eq!(now, lines);
    }
}

/// A crash does not give it more, and neither does another EvolOS that takes turns
/// with it.
#[test]
fn nobody_gets_six_more_by_starting_again() {
    let mut apart = Apart::separated(2, 1);
    apart.pass(120);
    let before = apart.writes(0);
    for second in 0..30 {
        for number in 0..5 {
            apart.write(1, &[second, number]);
            apart.settle();
        }
        apart.start(1);
        if second % 5 == 0 {
            apart.run_on(0, 0);
            apart.write(0, &[second, 77]);
            apart.run_on(0, 1);
        }
        apart.pass(1);
    }
    // A person has moved it twelve times, and each time the stick gets who runs it.
    let count = apart.writes(0) - before;
    assert!(count <= 6 + 3 + 12 + 6, "{count}");
}

fn from_leader(said: Vec<Vec<u8>>) -> Vec<FromLeader> {
    let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
    said.collect()
}

/// It would not understand the answers, and it never says that it does.
#[test]
fn an_older_evolos_with_automation_gets_no_answers() {
    let mut alone = Alone::leader();
    alone.begin(1);
    let state = |stream, data: &[u8]| ToLeader::State {
        stream,
        data: written(data),
        last: true,
    };
    let said = from_leader(alone.send(&state(1, b"notes")));
    assert_eq!(said, [FromLeader::Taken { stream: 1 }]);
    alone.apart.home.read_files(0);
    assert!(alone.pass(20).is_empty());
    assert_eq!(alone.apart.kept(0), b"notes");

    // One that does hears it, once the stick has it.
    alone.send(&ToLeader::Confirms { stream: 2 });
    let said = alone.begin(2);
    assert_eq!(said[0], FromLeader::Confirms { stream: 2 });
    let mut said = Vec::new();
    for data in [&b"one"[..], b"two"] {
        said.extend(from_leader(alone.send(&state(2, data))));
    }
    let taken = || FromLeader::Taken { stream: 2 };
    assert_eq!(said, [taken(), taken()]);
    said = from_leader(alone.pass(11));
    alone.apart.home.read_files(0);
    said.extend(from_leader(alone.go_on()));
    let kept = FromLeader::Kept {
        stream: 2,
        states: 2,
        result: YES,
    };
    assert_eq!(said, [kept]);
}

/// The second PC, after the first one has said this to a begun visit.
fn member(confirms: bool) -> (Alone, u32) {
    let mut alone = Alone::member();
    alone.fake().ways[0].1 += 1;
    let said = alone.go_on();
    let ToLeader::Begin { stream, .. } = postcard::from_bytes(said.last().unwrap()).unwrap() else {
        panic!("{said:?}");
    };
    if confirms {
        alone.send(&FromLeader::Confirms { stream });
    }
    let event = ControlEvent::Active(true);
    let sent = Duration::ZERO;
    alone.send(&FromLeader::Event {
        stream,
        sent,
        event,
    });
    alone.apart.listen(1);
    alone.apart.answers(1);
    (alone, stream)
}

fn to_leader(said: Vec<Vec<u8>>) -> Vec<ToLeader> {
    let said = said.iter().map(|data| postcard::from_bytes(data).unwrap());
    said.collect()
}

fn states(said: &[ToLeader]) -> usize {
    let is_state = |message: &&ToLeader| matches!(message, ToLeader::State { .. });
    said.iter().filter(is_state).count()
}

/// It keeps the state, but nobody can say so.
#[test]
fn an_older_active_manager_leads_to_a_no_and_not_to_silence() {
    let (mut alone, stream) = member(false);
    alone.apart.write(1, b"notes");
    let said = to_leader(alone.go_on());
    assert_eq!(states(&said), 1);
    let is_new = |message: &ToLeader| matches!(message, ToLeader::AtOnce { .. });
    assert!(!said.iter().any(is_new), "it does not know that");
    alone.apart.listen(1);
    assert_eq!(alone.apart.answers(1), [Err(NotKept::TooOld)]);
    alone.send(&FromLeader::Taken { stream });
    alone.apart.write(1, b"more");
    assert_eq!(states(&to_leader(alone.pass(3))), 1);
}

#[test]
fn an_active_manager_that_lies_can_only_answer_what_was_sent() {
    let (mut alone, stream) = member(true);
    let kept = |stream, states| FromLeader::Kept {
        stream,
        states,
        result: Err(NotKept::Stick),
    };
    alone.send(&kept(stream, 1));
    alone.apart.write(1, b"one");
    let said = to_leader(alone.go_on());
    assert_eq!(said.first(), Some(&ToLeader::AtOnce { stream }));
    assert_eq!(states(&said), 1);
    alone.apart.write(1, b"two");
    for (stream, states) in [
        (stream, 0),
        (stream, 2),
        (stream, u32::MAX),
        (stream + 1, 1),
    ] {
        alone.send(&kept(stream, states));
        alone.apart.listen(1);
        assert_eq!(alone.apart.answers(1), NOBODY);
    }
    for _ in 0..3 {
        alone.send(&kept(stream, 1));
    }
    alone.apart.listen(1);
    assert_eq!(alone.apart.answers(1), [Err(NotKept::Stick)]);
}

/// The marks of another EvolOS count as little as those of the own Automation.
#[test]
fn a_member_that_marks_all_of_its_states_gets_six() {
    let mut alone = Alone::leader();
    alone.pass(120);
    alone.send(&ToLeader::Confirms { stream: 1 });
    alone.begin(1);
    let before = alone.apart.center(0).devices.seat().changes();
    for second in 0..60 {
        for number in 0..20 {
            alone.send(&ToLeader::AtOnce { stream: 1 });
            let data = vec![second, number];
            let last = true;
            let stream = 1;
            alone.send(&ToLeader::State { stream, data, last });
        }
        alone.pass(1);
    }
    let count = alone.apart.center(0).devices.seat().changes() - before;
    assert!((10..=12).contains(&count), "{count}");
}

#[test]
fn only_a_person_with_the_devices_and_automation_starts_over() {
    let foreign = [STATE_FORM + 1, 9];
    let mut apart = Apart::separated(2, 1);
    apart.home.pcs[0].stick.state = StickState::Works;
    let seat = apart.center(0).devices.seat_mut();
    assert!(seat.keep(foreign.into()));
    apart.pass(1);
    // It runs there, and may be able to read it.
    for at in [0, 1] {
        apart.ask(at, DevicesRequest::StartAutomationOver);
        apart.pass(1);
        assert_eq!(apart.kept(0), foreign, "{at}");
    }
    let kitchen = apart.home.own_key(1);
    apart.run_on(0, 0);
    apart.ask(0, DevicesRequest::RemoveManager(kitchen));
    apart.pass(30);
    assert_eq!(apart.minds[0].state.as_deref(), Some(&foreign[..]));
    assert_eq!(apart.on_stick(0), foreign);
    apart.ask(0, DevicesRequest::StartAutomationOver);
    assert_eq!(apart.minds[0].state.as_deref(), Some(&b""[..]));
    assert_eq!(apart.on_stick(0), b"");
    apart.keep(0, b"notes");
    apart.settle();
    assert_eq!(apart.answers(0), [YES]);
    apart.ask(0, DevicesRequest::StartAutomationOver);
    assert_eq!(apart.kept(0), b"notes", "this one can be read");
}
