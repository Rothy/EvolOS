//! Both cells sleep like the real ones: they go on only after a message, or when
//! their own deadline is over.

use super::*;

impl Apart {
    /// Everybody who is awake does one round of the main loop, until all sleep.
    fn wake(&mut self) {
        for _ in 0..5000 {
            let mut is_asleep = true;
            for at in 0..self.minds.len() {
                let now = self.home.now_of(at);
                let due = self.center(at).deadline(now);
                let is_due = due.is_some_and(|due| due <= now);
                if !self.home.woken.remove(&at) && !is_due {
                    continue;
                }
                is_asleep = false;
                let effects = self.center(at).go_on(now);
                self.home.follow(at, effects);
                self.home.read_files(at);
                self.listen(at);
            }
            if is_asleep {
                return;
            }
        }
        panic!("nobody ever sleeps");
    }

    /// Time passes only from one deadline to the next.
    fn sleep(&mut self, seconds: u64) {
        let end = self.home.now + Duration::from_secs(seconds);
        for _ in 0..200 * (seconds + 1) {
            self.wake();
            if self.home.now == end {
                return;
            }
            let now = self.home.now;
            let all = 0..self.minds.len();
            let due = all.filter_map(|at| self.home.pcs[at].center.deadline(now));
            self.home.now = due.min().unwrap_or(end).clamp(now, end);
        }
        panic!("they wake up all the time");
    }

    fn ask_and_sleep(&mut self, at: usize, request: DevicesRequest) {
        self.home.ask(at, request);
        self.wake();
    }
}

/// Many times more than may be on their way at once.
#[test]
fn all_things_arrive_over_the_real_line() {
    const DEVICES: usize = 60;
    let mut home = Home::with_unit(2, DEVICES);
    let names = (0..MAX_FUNCTIONS as u8).map(|at| crate::tests::output(&format!("{at}"), at));
    let functions: Vec<_> = names.collect();
    for at in 0..DEVICES {
        let device = crate::managers_tests::device(at);
        home.pcs[0].center.devices.know(device, &functions, "");
    }
    let minds = (0..2).map(|_| Mind::default()).collect();
    let mut apart = Apart { home, minds };
    apart.start(0);
    apart.start(1);
    apart.home.join(1, "Kitchen");
    apart.wake();
    assert_eq!(apart.minds[1].active, Some(false));
    apart.minds[1].heard.clear();
    let kitchen = apart.home.own_key(1);
    apart.ask_and_sleep(0, DevicesRequest::RunAutomation(kitchen));
    let mind = &apart.minds[1];
    assert!(mind.active == Some(true) && mind.is_complete);
    assert_eq!(mind.things.len(), DEVICES * MAX_FUNCTIONS);
    assert_eq!(mind.heard.last(), Some(&ControlEvent::Complete));
}

#[test]
fn a_wish_a_question_and_a_state_get_there_while_all_sleep() {
    let mut apart = Apart::with_harm(2, 1);
    apart.sleep(1);
    let now = apart.home.now;
    apart.minds[1].open.insert(1);
    let thing = apart.light(0);
    let (id, on) = (1, true);
    apart.tell(1, ControlRequest::Switch { id, thing, on });
    apart.home.woken.insert(1);
    apart.wake();
    let number = apart.question(1).number;
    let agreed = true;
    apart.ask_and_sleep(1, DevicesRequest::Answer { number, agreed });
    assert_eq!(apart.minds[1].ends(), [(1, Ok(true))]);
    assert_eq!(apart.home.now, now, "nobody had to wait for a time");

    // The first one at once, the next one when it is time.
    for (state, seconds) in [(&b"first"[..], 0), (b"second", 10)] {
        apart.keep(1, state);
        apart.home.woken.insert(1);
        apart.sleep(seconds);
        assert_eq!(apart.kept(0), state);
        apart.wake();
        assert_eq!(apart.kept(1), state);
    }

    // Nobody says yes, and the question ends by itself.
    apart.tell(
        1,
        ControlRequest::Switch {
            id: 2,
            thing: apart.light(0),
            on: false,
        },
    );
    apart.minds[1].open.insert(2);
    apart.home.woken.insert(1);
    apart.sleep(61);
    let ends = apart.minds[1].ends();
    assert_eq!(ends, [(2, Err(ControlProblem::Declined))]);
    assert_eq!(apart.questions(1).last(), Some(&None));
}
