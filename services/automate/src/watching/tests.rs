use std::{format, vec::Vec};

use evolos_protocol::Proof;

use super::*;
use crate::answers::MOST_ANSWERS;

const COLD: i32 = -18_000;
const WARM: i32 = -5_000;

fn at(minutes: u64) -> Duration {
    Duration::from_secs(minutes * 60)
}

fn id(owner: u8, name: &str) -> ThingId {
    ThingId {
        owner: [owner; 16],
        name: name.into(),
    }
}

fn measured(owner: u8, value: i32, minute: u64) -> DeviceSensor {
    DeviceSensor {
        id: id(owner, "5F:temperature"),
        part: BEST.into(),
        is_certain: true,
        what: "temperature".into(),
        unit: "°C".into(),
        thousandths: Some(value),
        measured: Some(at(minute)),
        device: format!("Board {owner}"),
        room: None,
        is_reached: true,
    }
}

/// With a chat that always listens.
#[derive(Default)]
struct Home {
    watching: Watching,
    chat: BTreeMap<ThingId, Sensor>,
    answers: Vec<(u32, bool)>,
}

impl Home {
    fn listen(&mut self, minute: u64) {
        self.watching.look(at(minute));
        while let Some(event) = self.watching.next_for_chat(at(minute)) {
            match event {
                AutomationEvent::Sensor(sensor) => {
                    self.chat.insert(sensor.id.clone(), sensor);
                }
                AutomationEvent::SensorGone(id) => {
                    assert!(self.chat.remove(&id).is_some(), "the chat knew it");
                }
                AutomationEvent::Chosen { id } => self.answers.push((id, true)),
                AutomationEvent::NotChosen { id } => self.answers.push((id, false)),
                // There is always a net.
                AutomationEvent::Net { .. } => {}
                other => panic!("{other:?}"),
            }
        }
    }

    fn measure(&mut self, owner: u8, value: i32, minute: u64) {
        self.watching.bus([owner; 16], true, at(minute));
        self.watching
            .learn(measured(owner, value, minute), at(minute));
        self.listen(minute);
    }

    fn choose(&mut self, owner: u8, what_for: Use, minute: u64) {
        let sensor = id(owner, "5F:temperature");
        assert!(self.watching.choose(1, sensor, Some(what_for)));
        self.watching.sent();
        self.watching.kept(true, at(minute));
        self.listen(minute);
    }

    fn sensor(&self, owner: u8) -> &Sensor {
        &self.chat[&id(owner, "5F:temperature")]
    }
}

#[test]
fn an_answer_counts_once_it_is_saved() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    assert!(home.sensor(1).is_asked && home.sensor(1).what_for.is_none());

    let sensor = id(1, "5F:temperature");
    assert!(home.watching.choose(7, sensor.clone(), Some(Use::Freezer)));
    assert!(home.watching.is_waiting());
    assert_eq!(home.watching.purposes().len(), 1, "it is on its way");
    home.watching.sent();
    home.listen(0);
    assert!(home.answers.is_empty() && home.sensor(1).what_for.is_none());

    assert_eq!(home.watching.kept(false, at(0)), 1);
    home.listen(0);
    assert_eq!(home.answers, [(7, false)]);
    assert!(home.watching.purposes().is_empty() && home.sensor(1).what_for.is_none());

    home.choose(1, Use::Freezer, 0);
    assert_eq!(home.answers.last(), Some(&(1, true)));
    let sensor = home.sensor(1);
    assert_eq!(sensor.what_for, Some(Use::Freezer));
    assert_eq!(
        (sensor.watched, sensor.proof),
        (Watched::Well, Some(Proof::Waiting))
    );
}

#[test]
fn an_answer_without_a_word_from_the_storage_is_a_no_after_a_minute() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.measure(2, COLD, 0);
    let sensor = id(1, "5F:temperature");
    assert!(home.watching.choose(1, sensor, Some(Use::Freezer)));
    home.watching.sent();
    assert!(!home.watching.give_up(at(0)));
    let sensor = id(2, "5F:temperature");
    assert!(home.watching.choose(2, sensor, Some(Use::Freezer)));
    home.watching.sent();
    assert!(!home.watching.give_up(at(1) - Duration::from_secs(1)));
    assert!(home.watching.give_up(at(1)));
    home.listen(1);
    assert_eq!(home.answers, [(1, false)]);
    assert_eq!(
        home.watching.purposes().len(),
        1,
        "the next state has no trace"
    );

    // The words that come after all still belong to the right state.
    assert_eq!(home.watching.kept(true, at(1)), 0);
    assert_eq!(home.watching.kept(true, at(1)), 1);
    home.listen(1);
    assert_eq!(home.answers, [(1, false), (2, true)]);
    assert_eq!(home.sensor(1).what_for, None);
    assert_eq!(home.sensor(2).what_for, Some(Use::Freezer));
}

#[test]
fn each_state_answers_only_what_it_contains() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.measure(2, COLD, 0);
    let choose = |home: &mut Home, asked, owner| {
        let sensor = id(owner, "5F:temperature");
        assert!(home.watching.choose(asked, sensor, Some(Use::Freezer)));
        home.watching.sent();
    };
    home.watching.sent();
    choose(&mut home, 1, 1);
    choose(&mut home, 2, 2);
    home.watching.kept(true, at(0));
    home.listen(0);
    assert!(home.answers.is_empty(), "that one was older");
    home.watching.kept(true, at(0));
    home.listen(0);
    assert_eq!(home.answers, [(1, true)]);
    home.watching.kept(false, at(0));
    home.listen(0);
    assert_eq!(home.answers, [(1, true), (2, false)]);
    home.watching.kept(true, at(0));
}

#[test]
fn a_board_is_asked_about_its_best_value() {
    let mut home = Home::default();
    let other = |name: &str, part: &str| DeviceSensor {
        id: id(1, name),
        part: part.into(),
        ..measured(1, 30_000, 0)
    };
    let asked = |home: &Home| {
        let asked = home.chat.values().filter(|one| one.is_asked);
        asked.map(|one| one.id.name.clone()).collect::<Vec<_>>()
    };
    home.watching
        .learn(other("68:temperature", OWN_WARMTH), at(0));
    home.listen(0);
    assert!(asked(&home).is_empty(), "only its own warmth");
    home.watching
        .learn(other("6C:temperature", "FBM320"), at(0));
    home.listen(0);
    assert_eq!(asked(&home), ["6C:temperature"]);
    home.measure(1, 21_000, 0);
    assert_eq!(asked(&home), ["5F:temperature"]);
}

#[test]
fn a_sensor_that_never_comes_back_is_noticed() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    let purposes = home.watching.purposes();
    let is_settled = |one: &Purpose| one.has_settled;
    assert!(purposes.values().all(is_settled), "it was cold already");

    // After a restart, its device stays away.
    let mut home = Home::default();
    home.watching.remember(purposes.clone(), at(0));
    home.watching.bus([1; 16], true, at(0));
    home.watching.complete(at(0));
    home.listen(0);
    let sensor = home.sensor(1);
    assert_eq!(
        (sensor.from.as_str(), sensor.watched),
        ("Board 1", Watched::New)
    );
    assert_eq!(sensor.proof, None, "nobody holds it in the hand");
    home.listen(30);
    assert_eq!(home.sensor(1).watched, Watched::Silent { since: at(0) });

    // It was removed while EvolOS was off.
    let mut home = Home::default();
    home.watching.remember(purposes, at(0));
    home.watching.complete(at(0));
    home.listen(0);
    assert_eq!(home.sensor(1).watched, Watched::Gone);
    // Somebody pairs it again.
    home.watching.bus([1; 16], true, at(0));
    home.listen(0);
    assert_eq!(home.sensor(1).watched, Watched::New);
    home.watching.bus([1; 16], false, at(0));
    home.listen(0);
    assert_eq!(home.sensor(1).watched, Watched::Gone);
}

#[test]
fn a_sensor_without_a_purpose_stays_while_its_device_does() {
    let mut home = Home::default();
    for owner in [1, 2] {
        home.measure(owner, COLD, 0);
    }
    home.watching.disconnected(at(0));
    home.watching.bus([1; 16], true, at(0));
    home.watching.complete(at(0));
    home.listen(0);
    assert_eq!(home.chat.len(), 1, "it is only read later");
    assert_eq!(home.sensor(1).from, "Board 1");
}

#[test]
fn a_removed_device_does_not_take_its_automation_along() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.measure(2, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    for owner in [1, 2] {
        home.watching.gone(&id(owner, "5F:temperature"));
    }
    home.listen(0);
    assert_eq!(home.sensor(1).watched, Watched::Gone);
    assert_eq!(home.chat.len(), 1, "nobody needed the other one");
    assert_eq!(home.watching.purposes().len(), 1);

    let sensor = id(1, "5F:temperature");
    assert!(!home.watching.choose(5, sensor.clone(), Some(Use::Room)));
    assert!(home.watching.choose(6, sensor, None));
    home.watching.sent();
    home.watching.kept(true, at(1));
    home.listen(1);
    assert!(home.chat.is_empty() && home.watching.purposes().is_empty());
}

#[test]
fn a_lost_network_is_no_fault_of_forty_devices() {
    let mut home = Home::default();
    for owner in 0..40 {
        home.measure(owner, COLD, 0);
        home.choose(owner, Use::Freezer, 0);
    }
    // One of them is getting warm for long enough.
    for minute in 1..=21 {
        home.measure(0, WARM, minute);
    }
    for owner in 0..40 {
        let told = DeviceSensor {
            is_reached: false,
            ..measured(owner, if owner == 0 { WARM } else { COLD }, 0)
        };
        home.watching.learn(told, at(22));
    }
    home.listen(90);
    let states = home.chat.values().map(|one| one.watched);
    let (away, others): (Vec<_>, Vec<_>) =
        states.partition(|one| *one == Watched::Away { since: at(22) });
    assert_eq!(away.len(), 39);
    assert_eq!(others, [Watched::Alert { since: at(1) }], "this one stays");
}

#[test]
fn a_break_of_the_line_does_not_begin_the_time_again() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    let purposes = home.watching.purposes();
    for minute in 1..=15 {
        home.measure(1, WARM, minute);
    }
    home.watching.disconnected(at(0));
    home.watching.remember(purposes, at(16));
    home.watching.bus([1; 16], true, at(0));
    home.watching.complete(at(0));
    for minute in 16..=21 {
        home.measure(1, WARM, minute);
    }
    assert_eq!(home.sensor(1).watched, Watched::Alert { since: at(1) });
}

#[test]
fn an_answer_in_a_break_is_not_saved() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    let sensor = id(1, "5F:temperature");
    assert!(home.watching.choose(3, sensor, Some(Use::Fridge)));
    home.watching.sent();
    home.watching.disconnected(at(0));
    home.listen(0);
    assert_eq!(home.answers, [(3, false)]);
    assert_eq!(home.watching.kept(true, at(0)), 0, "an answer to nothing");
    home.watching.complete(at(0));
    home.listen(0);
    assert!(home.chat.is_empty(), "its device was not named again");
}

#[test]
fn a_hand_proves_it_only_with_new_values() {
    let mut home = Home::default();
    home.measure(1, 21_000, 0);
    home.choose(1, Use::Fridge, 0);
    home.watching.learn(measured(1, 25_000, 0), at(1));
    home.listen(1);
    assert_eq!(
        home.sensor(1).proof,
        Some(Proof::Waiting),
        "the same moment"
    );
    home.measure(1, 22_500, 1);
    assert_eq!(home.sensor(1).proof, Some(Proof::Works));
}

#[test]
fn only_what_is_new_is_told_and_a_new_chat_hears_all() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    home.watching.learn(measured(1, COLD, 1), at(1));
    assert_eq!(home.watching.next_for_chat(at(1)), None);
    assert!(home.watching.quiet(&id(1, "5F:temperature"), true));
    home.watching.chat_connected();
    home.chat.clear();
    home.listen(5);
    assert!(home.sensor(1).is_quiet && home.watching.purposes().values().all(|one| one.is_quiet));
}

#[test]
fn there_is_an_end_to_everything() {
    let mut home = Home::default();
    for number in 0..MAX_SENSORS + 5 {
        let mut told = measured(1, COLD, 0);
        told.id.owner[..8].copy_from_slice(&(number as u64).to_le_bytes());
        told.device = "x".repeat(5000);
        home.watching.learn(told, at(0));
    }
    assert_eq!(home.watching.all.len(), MAX_SENSORS);
    let ids: Vec<ThingId> = home
        .watching
        .all
        .keys()
        .take(MOST_PURPOSES + 1)
        .cloned()
        .collect();
    let first = ids[0].clone();
    for (at, id) in ids.into_iter().enumerate() {
        let is_taken = home.watching.choose(at as u32, id, Some(Use::Room));
        assert_eq!(is_taken, at < MOST_PURPOSES);
        home.watching.sent();
        home.watching.kept(true, at_start());
    }
    // One that is there can still be another one.
    let mut change = || home.watching.choose(0, first.clone(), Some(Use::Fridge));
    let taken = (0..100).filter(|_| change()).count();
    assert_eq!(taken, MOST_ANSWERS);
    for number in 0..MAX_SENSORS as u32 + 5 {
        let mut owner = [0xEE; 16];
        owner[..4].copy_from_slice(&number.to_le_bytes());
        home.watching.bus(owner, true, at_start());
    }
    assert_eq!(home.watching.owners.len(), MAX_SENSORS);
    let mut told = measured(1, COLD, 0);
    told.id.name = "x".repeat(MAX_NAME + 1);
    home.watching.all.clear();
    home.watching.learn(told, at_start());
    assert!(home.watching.all.is_empty());
}

fn at_start() -> Duration {
    at(0)
}

#[test]
fn the_same_answer_again_does_not_end_an_alert() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    for minute in 1..=21 {
        home.measure(1, WARM, minute);
    }
    home.choose(1, Use::Freezer, 21);
    assert_eq!(home.sensor(1).watched, Watched::Alert { since: at(1) });
    let mut purposes = home.watching.purposes().into_values();
    assert!(purposes.all(|one| one.has_settled));
    home.choose(1, Use::Fridge, 21);
    assert_eq!(home.sensor(1).what_for, Some(Use::Fridge));
}

#[test]
fn a_dead_sensor_is_noticed_beside_one_that_drops_out_now_and_then() {
    let mut home = Home::default();
    for owner in [1, 2] {
        home.measure(owner, COLD, 0);
        home.choose(owner, Use::Freezer, 0);
    }
    let lose = |home: &mut Home, owner, minute| {
        let told = DeviceSensor {
            is_reached: false,
            ..measured(owner, COLD, 0)
        };
        home.watching.learn(told, at(minute));
    };
    lose(&mut home, 1, 1);
    for round in 1..4 {
        lose(&mut home, 2, round * 20);
        home.measure(2, COLD, round * 20 + 1);
    }
    assert_eq!(home.sensor(1).watched, Watched::Silent { since: at(0) });
}

#[test]
fn a_device_that_is_paired_again_gets_its_time() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    home.watching.bus([1; 16], false, at(1));
    home.watching.bus([1; 16], true, at(120));
    home.listen(120);
    assert_eq!(home.sensor(1).watched, Watched::Well);
    home.listen(150);
    assert_eq!(home.sensor(1).watched, Watched::Silent { since: at(120) });
}

#[test]
fn without_device_management_no_sensor_is_to_blame() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    home.watching.disconnected(at(1));
    home.listen(90);
    assert_eq!(home.sensor(1).watched, Watched::Away { since: at(1) });
    home.watching.bus([1; 16], true, at(90));
    home.watching.complete(at(90));
    home.listen(90);
    assert_eq!(home.sensor(1).watched, Watched::Well);
}

#[test]
fn what_is_chosen_while_nothing_is_reached_waits_for_that() {
    let mut home = Home::default();
    for owner in [1, 2] {
        let told = DeviceSensor {
            is_reached: false,
            ..measured(owner, COLD, 0)
        };
        home.watching.bus([owner; 16], true, at(0));
        home.watching.learn(told, at(0));
    }
    home.choose(1, Use::Freezer, 0);
    assert_eq!(home.sensor(1).watched, Watched::Away { since: at(0) });
}

#[test]
fn a_late_answer_belongs_to_the_state_that_it_was_for() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    let sensor = id(1, "5F:temperature");
    let choose = |home: &mut Home, asked, what_for| {
        assert!(home.watching.choose(asked, sensor.clone(), Some(what_for)));
        home.watching.sent();
    };
    choose(&mut home, 1, Use::Room);
    home.watching.away(at(0));
    choose(&mut home, 2, Use::Freezer);
    home.watching.kept(true, at(0));
    home.listen(0);
    assert_eq!(home.answers, [(1, false)]);
    assert_eq!(home.sensor(1).what_for, None);
    // On a new channel, nobody answers what came before.
    home.watching.disconnected(at(0));
    choose(&mut home, 3, Use::Freezer);
    home.watching.kept(true, at(0));
    home.listen(0);
    assert_eq!(home.answers, [(1, false), (2, false), (3, true)]);
}

#[test]
fn the_card_shows_the_value_that_is_watched() {
    let mut home = Home::default();
    home.measure(1, COLD, 0);
    home.choose(1, Use::Freezer, 0);
    home.measure(1, WARM, 5);
    home.watching.learn(measured(1, COLD, 2), at(6));
    home.listen(6);
    assert_eq!(home.sensor(1).thousandths, Some(WARM));
}

#[test]
fn an_old_value_says_so_also_without_a_purpose() {
    let mut home = Home::default();
    home.measure(1, 21_000, 0);
    home.listen(29);
    assert_eq!(home.sensor(1).watched, Watched::Well);
    home.listen(30);
    assert_eq!(home.sensor(1).watched, Watched::Silent { since: at(0) });
}

#[test]
fn how_many_need_a_person_is_said_once() {
    let mut home = Home::default();
    for owner in [1, 2] {
        home.measure(owner, COLD, 0);
    }
    home.choose(1, Use::Freezer, 0);
    home.choose(2, Use::Outside, 0);
    assert_eq!(home.watching.look(at(29)), None);
    assert_eq!(home.watching.look(at(30)), Some(1), "one is only shown");
    assert_eq!(home.watching.look(at(31)), None);
    home.watching.quiet(&id(1, "5F:temperature"), true);
    assert_eq!(home.watching.look(at(32)), Some(0));
}

#[test]
fn the_names_of_devices_stay_short() {
    let mut home = Home::default();
    let mut told = measured(1, COLD, 0);
    told.device = "x".repeat(5000);
    home.watching.learn(told, at(0));
    assert!(
        home.watching
            .choose(1, id(1, "5F:temperature"), Some(Use::Room))
    );
    assert!(
        home.watching
            .purposes()
            .values()
            .all(|one| one.from.len() <= MAX_NAME)
    );
}
