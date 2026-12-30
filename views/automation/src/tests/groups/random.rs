//! Long stories by chance: things come and go, answers are lost, and somebody else
//! changes groups. What the view says is compared with a list of its own, and nothing that
//! somebody wanted may disappear without a word.

use std::collections::BTreeMap;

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
    let mut one = match chance.pick(5) {
        0 | 1 => window(owner, room, state),
        2 => contact(owner, room, state),
        _ => output(owner, ["lamp", "fan"][chance.pick(2)], room, state),
    };
    one.is_reached = chance.pick(5) > 0;
    one
}

fn some_group(chance: &mut Chance) -> Group {
    let count = chance.pick(5);
    let mut members = Vec::new();
    let mut turned = Vec::new();
    for _ in 0..count {
        if chance.pick(4) == 0 {
            members.push(Member::Device([chance.pick(7) as u8; 16]));
            continue;
        }
        let one = some_thing(chance);
        if one.kind == ThingKind::Contact && chance.pick(3) == 0 {
            turned.push(one.id.clone());
        }
        members.push(Member::Thing(one.id));
    }
    members.sort();
    members.dedup();
    turned.sort();
    turned.dedup();
    let tells = [
        None,
        Some(Tells::AtOnce),
        Some(Tells::AfterAWhile),
        Some(Tells::Never),
    ][chance.pick(4)];
    Group {
        turned,
        ..group(["A", "B", "Windows"][chance.pick(3)], members, tells)
    }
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

/// How many are on or open, how many are not, and how many there are.
#[derive(Default, Debug)]
struct Count {
    on: usize,
    off: usize,
    all: usize,
}

impl Count {
    fn add(&mut self, state: Option<bool>) {
        self.all += 1;
        self.on += usize::from(state == Some(true));
        self.off += usize::from(state == Some(false));
    }

    /// Whether this claim about them is true.
    fn allows(&self, claim: &str, missing: usize) -> bool {
        let (count, other) = match claim.rsplit(' ').next() {
            Some("on" | "open") => (self.on, 0),
            Some("off" | "closed") => (self.off, self.on),
            _ => return false,
        };
        let numbers = claim.split(|letter: char| !letter.is_ascii_digit());
        let numbers: Vec<usize> = numbers.filter_map(|one| one.parse().ok()).collect();
        let is_whole = count == self.all;
        if claim.contains(" that is there ") || claim.contains(" that are there ") {
            let said = numbers.first().copied().unwrap_or(1);
            missing > 0 && is_whole && said == count
        } else if claim.starts_with("All ") {
            missing == 0 && is_whole && numbers == [count]
        } else if claim.contains(" of ") {
            // Nobody hears that some are closed while others are open.
            other == 0 && count > 0 && numbers == [count, self.all]
        } else {
            missing == 0 && is_whole && count == 1
        }
    }
}

fn check_sentence(view: &Automation, group: &Group, things: &BTreeMap<ThingId, Thing>) {
    let mut own: BTreeMap<&ThingId, &Thing> = BTreeMap::new();
    let mut missing = 0;
    for member in &group.members {
        let before = own.len();
        let is_in = |id: &ThingId| match member {
            Member::Thing(one) => one == id,
            Member::Device(owner) => *owner == id.owner,
        };
        own.extend(things.iter().filter(|(id, _)| is_in(id)));
        let is_known = things.keys().any(is_in);
        missing += usize::from(own.len() == before && !is_known);
    }
    let is_watched = matches!(group.tells, Some(Tells::AtOnce | Tells::AfterAWhile));
    let mut contacts = own.values().filter(|one| one.kind == ThingKind::Contact);
    let are_windows = is_watched || contacts.all(|one| one.id.name == "window");
    let (mut of_contacts, mut of_outputs) = (Count::default(), Count::default());
    for (id, one) in &own {
        let state = one.reported.filter(|_| one.is_reached);
        match one.kind {
            ThingKind::Output => of_outputs.add(state),
            // On is closed, unless it is turned.
            _ if are_windows => {
                of_contacts.add(state.map(|on| on == group.turned.contains(id)));
            }
            _ => of_contacts.add(state),
        }
    }
    let sentence = view.how(group).sentence();
    let known = [&of_contacts, &of_outputs].map(|one| one.on + one.off > 0);
    if own.is_empty() {
        let is_nothing = sentence == "There is nothing in it.";
        assert_eq!(is_nothing, group.members.is_empty(), "{sentence}");
        return;
    }
    let mut said = [false; 2];
    for claim in sentence.split(". ") {
        let claim = claim.trim_end_matches('.').split(':').next().unwrap();
        if claim.is_empty() {
            continue;
        }
        let is_window = claim.ends_with("open") || claim.ends_with("closed");
        let is_contact = is_window || claim.contains("contact");
        said[usize::from(!is_contact)] = true;
        let of = if is_contact {
            &of_contacts
        } else {
            &of_outputs
        };
        let is_fitting = !is_contact || is_window == are_windows;
        assert!(
            of.allows(claim, missing) && is_fitting,
            "{sentence}: {of_contacts:?}, {of_outputs:?}, {missing} missing"
        );
    }
    assert_eq!(said, known, "{sentence}: {of_contacts:?}, {of_outputs:?}");
}

/// What somebody wanted of a group and what has not left yet: the group, and whether on.
type Wanted = BTreeMap<ThingId, (u32, bool)>;

/// Each of them still waits, or somebody hears of it, or it is so anyway.
fn check_wanted(view: &Automation, wanted: &mut Wanted) {
    wanted.retain(|id, (group, on)| {
        let Some(number) = view.things.number_of(id) else {
            return false;
        };
        let mut runs = view.groups.runs.iter();
        let run = runs.find(|run| run.group == *group);
        if run.is_some_and(|run| run.waiting.iter().any(|(one, _)| *one == number)) {
            return true;
        }
        let is_named =
            run.is_some_and(|run| run.failed.contains(&number) || run.dropped.contains(&number));
        let is_so = view.things.get(number).unwrap().reported == Some(*on);
        // Without the group, there is no place to say it.
        let is_gone = view.groups.get(*group).is_none();
        assert!(
            is_named || is_so || is_gone,
            "{id:?} was dropped without a word"
        );
        false
    });
}

const SIZES: [(i32, i32); 9] = [
    (1366, 768),
    (400, 700),
    (320, 200),
    (640, 300),
    (100, 100),
    (30, 768),
    (1366, 20),
    (5, 5),
    (1, 1),
];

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
        let mut things: BTreeMap<ThingId, Thing> = BTreeMap::new();
        let mut wanted = Wanted::new();
        for _ in 0..250 {
            // A switch of one thing that was used now.
            let mut single = None;
            match chance.pick(17) {
                0..4 => {
                    let one = some_thing(&mut chance);
                    things.insert(one.id.clone(), one.clone());
                    view.event(AutomationEvent::Thing(one));
                }
                4 => {
                    let id = some_thing(&mut chance).id;
                    things.remove(&id);
                    view.event(AutomationEvent::Gone(id));
                }
                5 => {
                    let (group, number) = (some_group(&mut chance), chance.pick(4) as u32);
                    let watched = some_watched(&mut chance, now);
                    tell(&mut view, number, &group, watched);
                }
                6 => view.event(AutomationEvent::GroupGone(chance.pick(4) as u32)),
                7 if chance.pick(5) == 0 => {
                    view.connected();
                    view.event(AutomationEvent::Devices(DevicesState::Active));
                    things.clear();
                    wanted.clear();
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
                11 | 12 => {
                    let (group, on) = (chance.pick(4) as u32, chance.pick(2) == 0);
                    let ids = view.outputs_to_switch(group, on);
                    wanted.retain(|_, (one, _)| *one != group);
                    wanted.extend(ids.iter().map(|id| (id.clone(), (group, on))));
                    let ids = ids.into_iter().map(|one| (one, chance.pick(3) == 0));
                    let ids = ids.collect();
                    view.switch_group(group, on, ids);
                }
                13 if chance.pick(3) == 0 => view.stop_group(chance.pick(4) as u32),
                14 => _ = view.alert().map(|_| view.see_alert()),
                _ => {
                    // Whatever can be used now, except for leaving the view.
                    let stops: Vec<Action> = view.stops.iter().map(|stop| stop.action).collect();
                    if !stops.is_empty() {
                        let action = stops[chance.pick(stops.len())];
                        if let Action::Switch(number, _) = action {
                            single = view.thing_of(number).cloned();
                        }
                        view.act(action);
                    }
                }
            }
            for effect in view.take_effects() {
                open.push(match effect {
                    AutomationRequest::Switch { id, thing, on } => {
                        let old = wanted.remove(&thing);
                        if single.as_ref() != Some(&thing) {
                            let old = old.map(|(_, on)| on);
                            assert_eq!(old, Some(on), "nobody wanted this: {thing:?}");
                        }
                        id
                    }
                    AutomationRequest::RemoveGroup { id, .. } => id,
                    AutomationRequest::SaveGroup { id, last, .. } if last => id,
                    _ => continue,
                });
            }
            check_wanted(&view, &mut wanted);
            for (_, known) in view.groups.all() {
                check_sentence(&view, &known.group, &things);
            }
            view.view(&mut fonts, SIZES[chance.pick(SIZES.len())]);
            // The keyboard would go in a circle.
            let stops: Vec<Action> = view.stops.iter().map(|stop| stop.action).collect();
            for (at, one) in stops.iter().enumerate() {
                assert!(!stops[at + 1..].contains(one), "{one:?} is there twice");
            }
            let of_groups = view.wishes.iter().filter(|wish| wish.group.is_some());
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
        assert!(!view.is_switching_any());
    }
}
