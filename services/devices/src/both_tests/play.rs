//! Any order of everything that can happen between three computers, two devices and the
//! people. The same number always leads to the same play.

use evolos_protocol::{MAX_WIFI_RULES, Updates};

use super::*;

const PLAYS: u64 = 120;
const STEPS: usize = 250;
const SHELVES: usize = 6;

struct Dice(u64);

impl Dice {
    /// SplitMix64
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ (mixed >> 31)) % sides as u64) as usize
    }

    fn one_of(&mut self, count: usize) -> bool {
        self.roll(count) == 0
    }
}

/// How often what happens that is no click.
#[derive(Clone, Copy)]
struct Trouble {
    lines: usize,
    roles: usize,
    chats: usize,
    power: usize,
}

struct Play {
    dice: Dice,
    people: People,
    trouble: Trouble,
}

impl Play {
    fn new(seed: u64) -> Play {
        let mut dice = Dice(seed);
        let mut home = Home::with_pcs_and_things(3, THINGS, true);
        // Each clock began at another time.
        for pc in &mut home.pcs {
            pc.ahead = std::time::Duration::from_secs(500 * dice.roll(3) as u64);
        }
        home.pass(1);
        let people = People::with(home, 3, SHELVES);
        // Each kind of trouble alone, and all of it together.
        let often = |kind: u64| match seed % 5 {
            4 => 60,
            one if one == kind => 30,
            _ => usize::MAX,
        };
        let trouble = Trouble {
            lines: often(0),
            roles: often(1),
            chats: often(2),
            power: often(3),
        };
        Play {
            dice,
            people,
            trouble,
        }
    }

    fn step(&mut self) {
        let at = self.dice.roll(3);
        let is_on = self.people.home.pcs[at].is_on;
        match self.dice.roll(10) {
            0..3 if is_on && self.people.all[at].has_chat => self.click(at),
            3 | 4 if is_on => self.people.home.wake(at),
            5 | 6 => self.deliver(),
            7 if is_on => {
                let most = self.dice.roll(12);
                self.people.home.take(at, most);
            }
            8 => {
                let time = [20, 200, 1500, 4000][self.dice.roll(4)];
                self.people.home.now += std::time::Duration::from_millis(time);
            }
            9 => self.people.pass(self.dice.one_of(4).into()),
            _ => {}
        }
        self.people.look();
        self.make_trouble(at);
        self.nothing_grows();
    }

    fn deliver(&mut self) {
        let lines = self.people.home.arriving();
        if lines.is_empty() {
            return;
        }
        let (to, line) = lines[self.dice.roll(lines.len())];
        let most = [1, 300, 2000, usize::MAX][self.dice.roll(4)];
        self.people.home.deliver(to, line, most);
    }

    fn click(&mut self, at: usize) {
        let thing = self.dice.roll(THINGS);
        let device = match self.dice.one_of(2) {
            true => self.people.thing(thing),
            false => shelf(self.dice.roll(SHELVES)),
        };
        let people = &mut self.people;
        let request = match self.dice.roll(20) {
            0..4 => people.switch(thing, self.dice.one_of(2)),
            4 => people.read(thing),
            5..8 => people.tag(device),
            8 => people.rename(device),
            9 => {
                people.rename_both(at, device);
                return;
            }
            10 => people.say(people.thing(thing)),
            11 => people.folders(),
            12 => people.set_wifi(),
            13 => people.rename_unit(),
            14 => people.introduce(),
            15 => {
                let mut known = people.all[at].screen.list.introductions.iter();
                let Some(one) = known.next() else { return };
                DevicesRequest::EndIntroduction {
                    id: 0,
                    introduction: one.introduction.clone(),
                }
            }
            16 => {
                let device = shelf(self.dice.roll(SHELVES));
                DevicesRequest::Remove { device }
            }
            17 => return people.plug(at, shelf(self.dice.roll(SHELVES + 2))),
            18 => {
                let updates = [Updates::Never, Updates::Manual][self.dice.roll(2)];
                DevicesRequest::Updates { device, updates }
            }
            _ => {
                let page = Some(device).filter(|key| people.all[at].screen.has(*key));
                DevicesRequest::Watch(page)
            }
        };
        self.people.click(at, request);
    }

    fn make_trouble(&mut self, at: usize) {
        let Trouble {
            lines,
            roles,
            chats,
            power,
        } = self.trouble;
        let (people, dice) = (&mut self.people, &mut self.dice);
        let is_on = people.home.pcs[at].is_on;
        if dice.one_of(lines) {
            match dice.roll(3) {
                0 => {
                    let lines: Vec<u32> = people.home.pcs[at].lines.keys().copied().collect();
                    lines.into_iter().for_each(|id| people.home.cut(at, id));
                }
                1 => people.home.breaks = Some((at, dice.roll(30))),
                _ => people.home.stands = people.home.stands.is_none().then_some(at),
            }
        }
        if dice.one_of(roles) && is_on {
            let next = people.key(dice.roll(3));
            let request = match dice.one_of(4) {
                true => DevicesRequest::TakeOver,
                false => DevicesRequest::ChangeActive(next),
            };
            // A cell goes on after each round, so before a person can want this.
            people.home.wake(at);
            people.home.ask(at, request);
        }
        if dice.one_of(chats) && is_on {
            if people.all[at].has_chat {
                people.end_chat(at);
            }
            if dice.one_of(3) {
                people.start_chat(at);
            }
            people.home.pcs[at].reads = dice.one_of(3);
        }
        if dice.one_of(power) {
            people.switch_pc(at, !is_on);
            people.home.pcs[at].reads = dice.one_of(3);
        }
        self.people.look();
    }

    fn nothing_grows(&self) {
        for pc in &self.people.home.pcs {
            // Two visits: each thing and each introduction once, what was edited, the flags,
            // one block and 16 answers. Behind them, what was removed last.
            let things = THINGS + SHELVES + 2;
            let one = 2 * (things + 1) + self.people.marks.min(40) + 5 + 5 + 16;
            assert!(pc.center.desk.kept() <= 2 * one + 40);
            assert!(pc.center.front.kept() <= 16 + 40 + 508 + self.people.marks);
        }
    }
}

#[test]
fn whatever_happens_everybody_agrees_in_the_end() {
    // `PLAY=406` for one of them, and `PLAY=406-500` for some.
    let only = std::env::var("PLAY").ok().map(|all| {
        let ends = all.split_once('-').unwrap_or((&all, &all));
        ends.0.parse().unwrap()..ends.1.parse::<u64>().unwrap() + 1
    });
    let plays = only.clone().unwrap_or(0..PLAYS);
    let mut fates = BTreeMap::new();
    for seed in plays {
        eprintln!("play {seed}");
        let mut play = Play::new(seed);
        for _ in 0..3 {
            let wires = [Wire::Cut, Wire::Joined, Wire::ByHand, Wire::ByHand];
            play.people.home.wire = wires[play.dice.roll(4)];
            for at in 0..3 {
                play.people.home.pcs[at].reads = play.dice.one_of(2);
            }
            for _ in 0..STEPS {
                play.step();
            }
            play.people.settle();
            assert!(play.people.all[0].screen.list.rules.len() <= MAX_WIFI_RULES);
        }
        for (fate, count) in play.people.fates {
            *fates.entry(fate).or_default() += count;
        }
    }
    // Otherwise it says nothing.
    let has_all = [Fate::Done, Fate::Not, Fate::Unknown, Fate::Gone]
        .iter()
        .all(|fate| fates.get(fate).is_some_and(|count: &usize| *count > 100));
    assert!(has_all || only.is_some(), "{fates:?}");
}
