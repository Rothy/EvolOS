//! An EvolOS of the own unit that says whatever it likes to the one with the
//! devices, over its own encrypted line.

use super::*;
use evolos_protocol::Contact;
use serde::Serialize;

use crate::apart::ToLeader;

impl Apart {
    /// Word for word. Returns whether there is a way to the other one.
    fn claim(&mut self, from: usize, to: usize, message: &impl Serialize) -> bool {
        let to = self.home.own_key(to);
        let data = postcard::to_allocvec(message).unwrap();
        let effects = self.center(from).say(to, &data);
        let is_sent = !effects.is_empty();
        self.home.follow(from, effects);
        is_sent
    }

    fn number(&mut self) -> u32 {
        let seat = self.center(0).devices.seat();
        seat.follower().unwrap().number()
    }

    /// Everything that the one with Automation could say.
    fn all_claims(&mut self, stream: u32, question: u32) -> Vec<ToLeader> {
        let mut all = vec![
            ToLeader::Heard { stream, count: 200 },
            ToLeader::State {
                stream,
                data: b"lies".into(),
                last: true,
            },
        ];
        for thing in 0..self.home.things.len() {
            all.push(ToLeader::Wish {
                stream,
                id: 77,
                thing: self.light(thing),
                on: true,
            });
        }
        for number in question.saturating_sub(2)..question + 3 {
            all.push(ToLeader::Answer {
                stream,
                number,
                agreed: true,
            });
        }
        all
    }

    /// The numbers of the lines there, to see that none of them has ended.
    fn lines(&self) -> Vec<u32> {
        self.home.pcs[0].lines.keys().copied().collect()
    }

    /// Wishes of the other EvolOS that a device has not answered.
    fn open_wishes(&mut self, thing: usize) -> usize {
        let device = &self.center(0).devices.all[thing];
        let numbers = (1 << 31)..(1 << 31) + 5000;
        numbers.filter(|number| device.has_wish(*number)).count()
    }
}

#[test]
fn a_member_without_the_role_changes_nothing() {
    let mut apart = Apart::with_harm(3, 2);
    apart.keep(1, b"notes");
    apart.pass(3);
    let lines = apart.lines();
    apart.wish(1, 1, 0, true);
    let question = apart.question(1);
    let number = apart.number();
    for stream in 0..8 {
        let begin = ToLeader::Begin { number, stream };
        assert!(apart.claim(2, 0, &begin), "it has a line and a copy");
        for claim in apart.all_claims(stream, question.number) {
            assert!(apart.claim(2, 0, &claim));
        }
        apart.settle();
    }
    apart.pass(20);
    assert!(!apart.is_on(0) && !apart.is_on(1));
    assert_eq!(apart.kept(0), b"notes");
    assert_eq!((apart.questions(0), apart.questions(1)), (vec![], vec![]));
    assert_eq!(apart.questions(2), []);
    assert_eq!(apart.lines(), lines);
    apart.answer(1, question.number, true);
    assert!(apart.is_on(0));
    assert_eq!(apart.minds[1].ends(), [(1, Ok(true))]);
}

#[test]
fn whoever_had_the_role_or_was_removed_changes_nothing() {
    for is_removed in [false, true] {
        let mut apart = Apart::with_harm(2, 1);
        apart.wish(1, 1, 0, true);
        let question = apart.question(1);
        let number = apart.number();
        if is_removed {
            let kitchen = apart.home.own_key(1);
            apart.ask(0, DevicesRequest::RemoveManager(kitchen));
        } else {
            apart.run_on(0, 0);
        }
        for (stream, later) in (0..8).flat_map(|stream| [(stream, 0), (stream, 1)]) {
            let number = number + later;
            apart.claim(1, 0, &ToLeader::Begin { number, stream });
            for claim in apart.all_claims(stream, question.number) {
                let is_sent = apart.claim(1, 0, &claim);
                assert_eq!(is_sent, !is_removed);
            }
            apart.settle();
        }
        apart.pass(20);
        assert!(!apart.is_on(0));
        assert_eq!(apart.kept(0), b"");
        assert_eq!(apart.active_minds()[0], 0);
        assert_eq!(apart.questions(0), []);
    }
}

/// It has the role, but does not wait for anything.
#[test]
fn a_flood_of_wishes_leaves_four_and_the_line_lives() {
    let mut apart = Apart::separated(3, 2);
    apart.home.things[0].0.is_silent = |_| true;
    let lines = apart.lines();
    let (number, stream) = (apart.number(), 700);
    apart.claim(1, 0, &ToLeader::Begin { number, stream });
    apart.settle();
    for id in 0..1000 {
        let thing = apart.light(0);
        let on = true;
        let wish = ToLeader::Wish {
            stream,
            id,
            thing,
            on,
        };
        assert!(apart.claim(1, 0, &wish));
        if id % 50 == 0 {
            apart.settle();
        }
        assert!(apart.open_wishes(0) <= MAX_WISHES);
    }
    assert_eq!(apart.open_wishes(0), MAX_WISHES);
    // The list, the devices and the others go on.
    let device = apart.home.things[1].0.key();
    let name = "Desk".into();
    apart.ask(0, DevicesRequest::Rename { device, name });
    let function = LIGHT.into();
    let order = DevicesRequest::Switch {
        id: 5,
        device,
        function,
        on: true,
        agreed: true,
    };
    apart.ask(0, order);
    assert!(apart.is_on(1));
    for at in [1, 2] {
        assert_eq!(apart.home.names(at)[1].1, "Desk");
        let manager = apart.home.manager(0, at).unwrap();
        assert!(manager.has_all && manager.contact == Contact::Connected);
    }
    assert_eq!(apart.lines(), lines);
    // Its real Automation begins again, and all is as before.
    apart.home.things[0].0.is_silent = |_| false;
    apart.start(1);
    apart.pass(30);
    apart.wish(1, 1, 0, false);
    apart.pass(5);
    assert_eq!(apart.minds[1].ends(), [(1, Ok(false))]);
    assert_eq!(apart.open_wishes(0), 0);
}

#[test]
fn a_flood_of_states_reaches_all_sticks_every_ten_seconds() {
    let mut apart = Apart::separated(3, 1);
    let lines = apart.lines();
    let (number, stream) = (apart.number(), 700);
    apart.claim(1, 0, &ToLeader::Begin { number, stream });
    let changes = |apart: &mut Apart, at: usize| apart.center(at).devices.seat().changes();
    let before = [0, 1, 2].map(|at| changes(&mut apart, at));
    for second in 0..60 {
        for number in 0..20 {
            let data = vec![second, number];
            let last = true;
            assert!(apart.claim(1, 0, &ToLeader::State { stream, data, last }));
        }
        apart.pass(1);
    }
    for (at, before) in before.into_iter().enumerate() {
        let count = changes(&mut apart, at) - before;
        assert!((5..=7).contains(&count), "{at}: {count}");
    }
    apart.pass(20);
    for at in 0..3 {
        assert_eq!(apart.kept(at), [59, 19], "{at}");
    }
    assert_eq!(apart.lines(), lines);
}

/// It can ask for the devices and refuse them again, as often as it likes and
/// without any person. Each time, nothing new begins here for a moment.
#[test]
fn handovers_do_not_hurry_a_flood_of_states() {
    let mut apart = Apart::separated(3, 1);
    let (number, stream) = (apart.number(), 700);
    apart.claim(1, 0, &ToLeader::Begin { number, stream });
    let before = apart.center(0).devices.seat().changes();
    for second in 0..60 {
        for number in 0..20 {
            let data = vec![second, number];
            let last = true;
            apart.claim(1, 0, &ToLeader::State { stream, data, last });
            for is_paused in [true, false] {
                apart.center(0).devices.seat_mut().pause(is_paused);
                apart.go_on(0);
            }
        }
        apart.pass(1);
    }
    let count = apart.center(0).devices.seat().changes() - before;
    // Every two seconds as in one handover, and once more every ten seconds.
    assert!(count <= 38, "{count}");
}
