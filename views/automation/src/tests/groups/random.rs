//! Long stories by chance: things come and go, answers are lost, and somebody else
//! changes groups.

use super::*;

struct Chance(u32);

impl Chance {
    fn pick(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (self.0 >> 16) as usize % most
    }
}

fn some_thing(chance: &mut Chance) -> Thing {
    let owner = chance.pick(6) as u8;
    let room = ["Kitchen", "Bath", "kitchen", ""][chance.pick(4)];
    let state = [None, Some(true), Some(false)][chance.pick(3)];
    let mut one = if chance.pick(2) == 0 {
        window(owner, room, state)
    } else {
        output(owner, ["lamp", "fan"][chance.pick(2)], room, state)
    };
    one.is_reached = chance.pick(5) > 0;
    one
}

fn some_group(chance: &mut Chance) -> Group {
    let count = chance.pick(5);
    let members = (0..count).map(|_| {
        if chance.pick(4) == 0 {
            Member::Device([chance.pick(7) as u8; 16])
        } else {
            Member::Thing(some_thing(chance).id)
        }
    });
    let mut members: Vec<Member> = members.collect();
    members.dedup();
    let tells = [None, Some(Tells::AtOnce), Some(Tells::AfterAWhile)][chance.pick(3)];
    group(["A", "B", "Windows"][chance.pick(3)], members, tells)
}

fn some_watched(chance: &mut Chance, now: Duration) -> Watched {
    let since = now.saturating_sub(Duration::from_secs(chance.pick(4000) as u64));
    match chance.pick(6) {
        0 => Watched::Alert { since },
        1 => Watched::Silent { since },
        2 => Watched::Gone,
        3 => Watched::Away { since },
        _ => Watched::Well,
    }
}

#[test]
fn whatever_happens_the_view_stays_sane() {
    let mut fonts = Fonts::new();
    for round in 0..40 {
        let mut chance = Chance(round * 77 + 5);
        let mut now = NOW;
        let mut view = with([]);
        view.tick(now);
        // Requests that nobody has answered yet.
        let mut open: Vec<u32> = Vec::new();
        for _ in 0..250 {
            match chance.pick(16) {
                0..4 => view.event(AutomationEvent::Thing(some_thing(&mut chance))),
                4 => view.event(AutomationEvent::Gone(some_thing(&mut chance).id)),
                5 => {
                    let (group, number) = (some_group(&mut chance), chance.pick(4) as u32);
                    let watched = some_watched(&mut chance, now);
                    tell(&mut view, number, &group, watched);
                }
                6 => view.event(AutomationEvent::GroupGone(chance.pick(4) as u32)),
                7 if chance.pick(5) == 0 => {
                    view.connected();
                    view.event(AutomationEvent::Devices(DevicesState::Active));
                }
                8 => {
                    now += Duration::from_secs(chance.pick(60) as u64);
                    view.tick(now);
                }
                9 | 10 if !open.is_empty() => {
                    let id = open.remove(chance.pick(open.len()));
                    let on = chance.pick(2) == 0;
                    view.event(match chance.pick(4) {
                        0 => AutomationEvent::Chosen { id },
                        1 => AutomationEvent::NotChosen { id },
                        2 => AutomationEvent::Switched { id, on },
                        _ => AutomationEvent::Failed {
                            id,
                            problem: ControlProblem::Busy,
                        },
                    });
                }
                11 => {
                    let (group, on) = (chance.pick(4) as u32, chance.pick(2) == 0);
                    let things = view.outputs_to_switch(group, on).into_iter();
                    let things = things.map(|one| (one, chance.pick(3) == 0)).collect();
                    view.switch_group(group, on, things);
                }
                12 => _ = view.alert().map(|_| view.see_alert()),
                _ => {
                    // Whatever can be used now, except for leaving the view.
                    let stops: Vec<Action> = view.stops.iter().map(|stop| stop.action).collect();
                    if !stops.is_empty() {
                        view.act(stops[chance.pick(stops.len())]);
                    }
                }
            }
            for effect in view.take_effects() {
                open.push(match effect {
                    AutomationRequest::Switch { id, .. }
                    | AutomationRequest::RemoveGroup { id, .. } => id,
                    AutomationRequest::SaveGroup { id, last, .. } if last => id,
                    _ => continue,
                });
            }
            let size = [(1366, 768), (400, 700), (320, 200)][chance.pick(3)];
            view.view(&mut fonts, size);
            // The keyboard would go in a circle.
            let stops: Vec<Action> = view.stops.iter().map(|stop| stop.action).collect();
            for (at, one) in stops.iter().enumerate() {
                assert!(!stops[at + 1..].contains(one), "{one:?} is there twice");
            }
            let of_groups = view.wishes.iter().filter(|wish| wish.run.is_some());
            assert!(of_groups.clone().count() <= crate::groups::MOST_AT_ONCE);
            assert!(of_groups.filter(|wish| wish.needs_yes).count() <= 1);
            let _ = (view.question_key(), view.asks_by_itself(), view.may_alert());
        }
        // Without any news, everything that waits comes to an end.
        for _ in 0..20 {
            now += Duration::from_secs(95);
            view.tick(now);
            view.take_effects();
        }
        assert!(!view.is_waiting(), "round {round}");
        assert_eq!(view.switches_group(), None);
    }
}
