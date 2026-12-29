//! Introductions and wishes of Automation at the same devices, with the code of
//! real ones, and with time that only passes until the next deadline.

use std::{collections::BTreeMap, time::Duration};

use evolos_device::{Permit, Reply, Request, Rights, Target};
use evolos_protocol::{
    ControlEvent, ControlRequest, DevicesEvent, DevicesRequest, Harm, Introduction,
    IntroductionState, Question, Said, ThingId,
};

use crate::{Center, center_tests::Home, device::things::owner};

const LIGHT: &str = "light";

fn hear(center: &mut Center) -> Vec<ControlEvent> {
    std::iter::from_fn(|| center.next_control()).collect()
}

struct Joined {
    home: Home,
}

impl Joined {
    fn new(count: usize) -> Joined {
        let mut home = Home::new(count);
        home.seconds(1);
        home.accept_all();
        let effects = home.center.control_connected();
        home.follow(effects);
        hear(&mut home.center);
        home.events.clear();
        Joined { home }
    }

    fn what(&self, asks: usize, name: &str, acts: usize) -> Introduction {
        Introduction {
            asks: self.home.things[asks].device.key(),
            name: name.into(),
            acts: self.home.things[acts].device.key(),
            function: LIGHT.into(),
        }
    }

    fn wish(&mut self, id: u32, thing: usize, on: bool) {
        let thing = ThingId {
            owner: owner(&self.home.things[thing].device.key()),
            name: LIGHT.into(),
        };
        let request = ControlRequest::Switch { id, thing, on };
        let effects = self.home.center.control(request, self.home.now);
        self.home.follow(effects);
    }

    fn say(&mut self, thing: usize, harm: Harm) {
        let device = self.home.things[thing].device.key();
        self.home.chat(DevicesRequest::Say {
            device,
            function: LIGHT.into(),
            said: Said {
                about: "a lamp".into(),
                harm,
            },
        });
    }

    fn permits(&mut self, thing: usize) -> Vec<Permit> {
        match self.home.things[thing].device.over_cable(Request::Permits) {
            Reply::Permits(all) => all.into_iter().collect(),
            other => panic!("{other:?}"),
        }
    }

    fn targets(&mut self, thing: usize) -> Vec<Target> {
        match self.home.things[thing].device.over_cable(Request::Targets) {
            Reply::Targets(all) => all.into_iter().collect(),
            other => panic!("{other:?}"),
        }
    }

    fn states(&self) -> Vec<(Introduction, IntroductionState)> {
        let all = self.home.center.devices.introducing.show();
        let all = all.map(|event| match event {
            DevicesEvent::Introduced(info) => (info.introduction, info.state),
            other => panic!("{other:?}"),
        });
        all.collect()
    }
}

/// Numbers that look random and are the same in each run.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
        (self.0 >> 33) as usize % most
    }
}

const QUIET: [fn(&Request) -> bool; 6] = [
    |_| false,
    |_| false,
    |request| matches!(request, Request::Permit(_) | Request::Forbid(_)),
    |request| matches!(request, Request::SetTarget(_) | Request::RemoveTarget(_)),
    |request| matches!(request, Request::Switch { .. }),
    |_| true,
];

/// Whatever happens in whatever order: everybody who waits gets one answer, and
/// in the end the devices have exactly what EvolOS says.
#[test]
fn both_at_once_break_no_rule() {
    let (mut introduced, mut switched, mut not_introduced) = (0, 0, 0);
    for seed in 0..20 {
        let count = if seed % 3 == 0 { 9 } else { 3 };
        let mut all = Joined::new(count);
        let mut chance = Chance(seed);
        let mut wishes = BTreeMap::<u32, Duration>::new();
        let mut orders = BTreeMap::<u32, Duration>::new();
        let mut question: Option<Question> = None;
        for id in 0..250u32 {
            let (one, other) = (chance.below(count), chance.below(count));
            match chance.below(20) {
                0..4 if all.home.center.hears_control() => {
                    wishes.insert(id, all.home.now);
                    all.wish(id, one, chance.below(2) == 0);
                }
                4..8 => {
                    let name = ["lamp", "Lamp", "fan", "heater", "door"][chance.below(5)];
                    let introduction = all.what(one, name, other);
                    orders.insert(id, all.home.now);
                    all.home
                        .chat(DevicesRequest::Introduce { id, introduction });
                }
                8 | 9 => {
                    let states = all.states();
                    if !states.is_empty() {
                        let introduction = states[chance.below(states.len())].0.clone();
                        orders.insert(id, all.home.now);
                        all.home
                            .chat(DevicesRequest::EndIntroduction { id, introduction });
                    }
                }
                10 => {
                    if let Some(number) = question.as_ref().map(|one| one.number) {
                        let agreed = chance.below(3) > 0;
                        all.home.chat(DevicesRequest::Answer { number, agreed });
                    }
                }
                11 => all.say(one, [Harm::Harmless, Harm::Possible][chance.below(2)]),
                12 => {
                    let rights = Rights {
                        control: chance.below(3) > 0,
                        develop: chance.below(3) > 0,
                        ..Rights::ALL
                    };
                    let device = all.home.things[one].device.key();
                    all.home.chat(DevicesRequest::Allow { device, rights });
                }
                13 => all.home.pull_out(one),
                14 => (0..count).for_each(|one| all.home.things[one].is_on = true),
                15 => {
                    all.home.things[one].device.is_silent = QUIET[chance.below(6)];
                }
                16 if chance.below(5) == 0 => {
                    let effects = all.home.center.control_connected();
                    all.home.follow(effects);
                    wishes.clear();
                }
                17 if chance.below(3) == 0 => {
                    let effects = all.home.center.network_lost(all.home.now);
                    all.home.follow(effects);
                    // The devices notice it too.
                    for thing in 0..count {
                        all.home.pull_out(thing);
                        all.home.things[thing].is_on = true;
                    }
                    let effects = all.home.center.network_connected(all.home.now);
                    all.home.follow(effects);
                }
                _ => all.home.seconds(chance.below(8) as u64),
            }
            all.home.seconds(0);
            if seed % 2 == 0 {
                all.home.seconds(chance.below(3) as u64);
            }
            for event in std::mem::take(&mut all.home.events) {
                match event {
                    DevicesEvent::Done { id } => {
                        introduced += 1;
                        assert!(orders.remove(&id).is_some(), "{seed}: {id} twice");
                    }
                    DevicesEvent::NotIntroduced { id, .. } | DevicesEvent::Failed { id, .. } => {
                        not_introduced += 1;
                        assert!(orders.remove(&id).is_some(), "{seed}: {id} twice");
                    }
                    DevicesEvent::Question(new) => {
                        assert!(new.is_none() || question.is_none(), "a second question");
                        question = new;
                    }
                    _ => {}
                }
            }
            for event in hear(&mut all.home.center) {
                match event {
                    ControlEvent::Switched { id, .. } | ControlEvent::Failed { id, .. } => {
                        switched += u32::from(matches!(event, ControlEvent::Switched { .. }));
                        assert!(wishes.remove(&id).is_some(), "{seed}: {id} twice");
                    }
                    _ => {}
                }
            }
            let now = all.home.now;
            let is_late = |since: &Duration| now - *since > Duration::from_secs(240);
            assert!(
                !orders.values().any(is_late),
                "{seed}: {orders:?} at {now:?}"
            );
            assert!(
                !wishes.values().any(is_late),
                "{seed}: {wishes:?} at {now:?}"
            );
        }
        for one in 0..count {
            all.home.things[one].device.is_silent = |_| false;
            all.home.things[one].is_on = true;
            let device = all.home.things[one].device.key();
            let rights = Rights::ALL;
            all.home.chat(DevicesRequest::Allow { device, rights });
        }
        all.home.seconds(400);
        let states = all.states();
        for (what, state) in &states {
            assert!(
                matches!(state, IntroductionState::Known | IntroductionState::Lost),
                "{seed}: {what:?} {state:?}"
            );
        }
        let known = states
            .iter()
            .filter(|(_, state)| *state == IntroductionState::Known)
            .count();
        let targets: usize = (0..count).map(|one| all.targets(one).len()).sum();
        let permits: usize = (0..count).map(|one| all.permits(one).len()).sum();
        let lost = states.len() - known;
        assert!(
            (known..=known + lost).contains(&targets),
            "{seed}: {states:?} {targets}"
        );
        assert!(
            (known..=known + lost).contains(&permits),
            "{seed}: {states:?} {permits}"
        );
    }
    assert!(introduced > 100 && not_introduced > 100 && switched > 100);
}
