//! An EvolOS that lost its power starts with files from before: the list, what
//! Automation has to remember, or both.

use super::*;

/// The list and the record.
type Stick = [Vec<u8>; 2];

impl Apart {
    fn stick(&self, at: usize) -> Stick {
        let list = self.home.pcs[at].center.devices.save();
        [list, self.home.record(at)]
    }

    fn restart_with(&mut self, at: usize, [list, record]: &Stick) {
        self.home.switch_off(at);
        self.home.switch_on_from(at, list, record);
        self.home.connect_things(at);
        self.start(at);
    }

    fn leads(&self, at: usize) -> bool {
        !self.home.pcs[at].center.devices.is_passive()
    }

    /// One has the devices, all say the same about Automation, and only that one
    /// runs it.
    fn assert_agreed(&mut self, seed: u64) {
        let count = self.minds.len();
        let leaders: Vec<usize> = (0..count).filter(|at| self.leads(*at)).collect();
        let [leader] = leaders[..] else {
            panic!("{seed}: {leaders:?}");
        };
        let record = self.home.record(leader);
        let runs_on = |at: usize| self.home.pcs[at].center.devices.seat().runs_on();
        for at in 0..count {
            assert_eq!(self.home.record(at), record, "{seed}: {at}");
            assert_eq!(runs_on(at), runs_on(leader), "{seed}: {at}");
        }
        let active = self.active_minds();
        let keys: Vec<_> = active.iter().map(|at| self.home.own_key(*at)).collect();
        assert_eq!(keys, [runs_on(leader).unwrap()], "{seed}");
        self.assert_named(active[0], leader);
    }
}

#[test]
fn an_active_manager_with_old_files_is_still_right() {
    for is_old in [[true, false], [false, true], [true, true]] {
        let mut apart = Apart::with_harm(3, 1);
        apart.keep(1, b"first");
        apart.pass(15);
        let before = apart.stick(0);
        apart.keep(1, b"second");
        let device = apart.home.things[0].0.key();
        let name = "Desk".into();
        apart.ask(0, DevicesRequest::Rename { device, name });
        apart.run_on(0, 2);
        apart.pass(15);
        assert_eq!(apart.active_minds(), [2]);
        let now = apart.stick(0);
        let stick = [0, 1].map(|file| match is_old[file] {
            true => before[file].clone(),
            false => now[file].clone(),
        });
        apart.restart_with(0, &stick);
        apart.pass(60);
        apart.assert_agreed(0);
        // Its record counts, as its list does.
        let who = if is_old[1] { 1 } else { 2 };
        assert_eq!(apart.active_minds(), [who], "{is_old:?}");
        assert!(!apart.is_on(0), "no file switches anything");
        apart.questions(who);
        apart.minds[who].ends();
        apart.wish(who, 1, 0, true);
        let question = apart.question(who);
        apart.answer(who, question.number, true);
        assert_eq!(apart.minds[who].ends(), [(1, Ok(true))]);
    }
}

/// Copies, moves and cuts in any order. Nobody ever agrees, so nothing is ever
/// switched.
#[test]
fn with_files_from_before_all_agree_in_the_end() {
    let (mut moved, mut old) = (0, 0);
    for seed in 0..12 {
        let mut apart = Apart::with_harm(3, 1);
        let mut chance = Chance(seed);
        let mut before = [0, 1, 2].map(|at| apart.stick(at));
        for step in 0..60 {
            let (at, other) = (chance.below(3), chance.below(3));
            match chance.below(12) {
                0 | 1 if apart.leads(at) => {
                    moved += 1;
                    apart.run_on(at, other);
                }
                2 => {
                    let key = apart.home.own_key(other);
                    apart.ask(at, DevicesRequest::ChangeActive(key));
                }
                3 => apart.ask(at, DevicesRequest::TakeOver),
                4 | 5 => apart.keep(at, &[step as u8, at as u8]),
                6 => before[at] = apart.stick(at),
                7 | 8 => {
                    // Whoever forgets that it is the active one leaves the others
                    // without one. Only a person can help then.
                    let rank = |apart: &Apart| {
                        let unit = apart.home.pcs[at].center.devices.unit();
                        unit.map(|unit| unit.role.rank())
                    };
                    let is_old = [chance.below(2) == 0, chance.below(2) == 0];
                    let (led, was, now) = (apart.leads(at), rank(&apart), apart.stick(at));
                    let stick = [0, 1].map(|file| match is_old[file] {
                        true => before[at][file].clone(),
                        false => now[file].clone(),
                    });
                    apart.restart_with(at, &stick);
                    if led && rank(&apart) != was {
                        apart.restart_with(at, &[now[0].clone(), stick[1].clone()]);
                    }
                    old += usize::from(is_old != [false; 2]);
                }
                9 => {
                    let line = apart.home.pcs[at].lines.keys().next().copied();
                    if let Some(line) = line {
                        apart.home.cut(at, line);
                    }
                }
                10 if apart.center(at).hears_control() => apart.wish(at, step, 0, true),
                _ => apart.pass(chance.below(20) as u64),
            }
            apart.settle();
            for at in 0..3 {
                apart.assert_shown(at);
            }
            assert!(!apart.is_on(0), "{seed}: nobody agreed");
        }
        apart.pass(200);
        apart.assert_agreed(seed);
        for mind in &apart.minds {
            assert_eq!(mind.answers.len(), mind.wanted.len(), "{seed}");
        }
    }
    assert!(moved > 20 && old > 40, "{moved} and {old}");
}
