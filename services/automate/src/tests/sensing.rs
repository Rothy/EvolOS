//! What a sensor is for, from the answer of a person until after a restart.

use evolos_protocol::{DeviceSensor, Use, Watched};

use super::*;

const BOARD: [u8; 16] = [9; 16];
const COLD: i32 = -18_000;
const WARM: i32 = -5_000;

fn sensor() -> ThingId {
    ThingId {
        owner: BOARD,
        name: "5F:temperature".into(),
    }
}

impl Home {
    /// Device management is there, with one board that measures.
    fn with_sensor(state: Option<&[u8]>) -> Home {
        let mut home = Home::empty();
        home.name_sensor(state);
        home
    }

    fn name_sensor(&mut self, state: Option<&[u8]>) {
        self.automation.devices_connected(self.time);
        self.unsaved = 0;
        self.tell(ControlEvent::Active(true));
        if let Some(state) = state {
            self.remember(state);
        }
        self.name_bus(true);
        self.tell(ControlEvent::Complete);
        self.sense(COLD);
    }

    fn sense(&mut self, value: i32) {
        self.time += Duration::from_secs(1);
        let told = DeviceSensor {
            id: sensor(),
            part: "HTS221".into(),
            is_certain: true,
            what: "temperature".into(),
            unit: "°C".into(),
            thousandths: Some(value),
            measured: Some(self.time),
            device: "Board".into(),
            room: None,
            is_reached: true,
        };
        self.automation
            .devices(ControlEvent::Sensor(told), self.time);
        self.go_on();
    }

    fn name_bus(&mut self, is_accepted: bool) {
        let owner = BOARD;
        self.tell(ControlEvent::Bus { owner, is_accepted });
    }

    fn choose(&mut self, id: u32, what_for: Option<Use>) -> Option<Note> {
        let request = AutomationRequest::Choose {
            id,
            sensor: sensor(),
            what_for,
        };
        let note = self.automation.chat(request, self.time);
        self.go_on();
        note
    }

    fn wait_a_minute(&mut self) {
        self.time += Duration::from_secs(60);
        self.automation.look(self.time);
        self.go_on();
    }

    fn what_for(&self) -> Option<Use> {
        self.sensors[&sensor()].what_for
    }
}

/// What is saved once the board is in the freezer.
fn freezer_is_watched() -> Vec<u8> {
    let mut home = Home::with_sensor(None);
    home.choose(1, Some(Use::Freezer));
    home.save(true);
    home.kept.pop().unwrap()
}

#[test]
fn an_answer_is_saved_and_there_after_a_restart() {
    let mut home = Home::with_sensor(None);
    assert!(home.sensors[&sensor()].is_asked);
    assert_eq!(home.choose(1, Some(Use::Freezer)), None);
    let state = home.kept_once();
    assert_eq!((home.answers(), home.what_for()), (vec![], None));
    assert_eq!(home.save(true), Some(Note::Watches(1)));
    assert_eq!(home.answers(), [(1, true)]);
    assert_eq!(home.what_for(), Some(Use::Freezer));

    let mut home = Home::with_sensor(Some(&state));
    assert_eq!(home.what_for(), Some(Use::Freezer));
    // The same answer once more is an answer too.
    home.kept.clear();
    home.choose(2, Some(Use::Freezer));
    home.kept_once();
    home.save(true);
    assert_eq!(home.answers(), [(2, true)]);
}

#[test]
fn what_could_not_be_saved_does_not_count() {
    let mut home = Home::with_sensor(None);
    home.choose(1, Some(Use::Freezer));
    home.kept.clear();
    assert_eq!(home.save(false), Some(Note::NotSaved));
    assert_eq!((home.answers(), home.what_for()), (vec![(1, false)], None));
    // Perhaps it was saved in spite of that, so it goes again without the answer.
    let state = home.kept_once();
    assert_eq!(home.save(false), None);
    assert!(home.kept.is_empty(), "it does not try all the time");
    home.wait_a_minute();
    assert_eq!(home.kept_once(), state, "but again after a while");
    assert_eq!(home.save(true), None);
    home.wait_a_minute();
    assert!(home.kept.is_empty());
    let home = Home::with_sensor(Some(&state));
    assert_eq!(home.what_for(), None);
}

#[test]
fn who_cannot_save_refuses_at_once() {
    let mut passive = Home::with_sensor(Some(&freezer_is_watched()));
    passive.tell(ControlEvent::Active(false));
    assert_eq!(passive.what_for(), None, "the other EvolOS watches it");

    let mut foreign = Home::with_sensor(Some(&[9, 9]));
    let mut lost = Home::with_sensor(None);
    lost.automation.devices_lost(lost.time);
    for home in [&mut passive, &mut foreign, &mut lost] {
        home.kept.clear();
        assert_eq!(home.choose(4, Some(Use::Fridge)), Some(Note::NotSaved));
        assert_eq!(home.answers(), [(4, false)]);
        assert!(home.kept.is_empty());
    }
}

#[test]
fn a_break_while_it_is_saved_leaves_what_was_saved() {
    for was_saved in [true, false] {
        let mut home = Home::with_sensor(None);
        home.choose(1, Some(Use::Freezer));
        let state = home.kept.pop().unwrap();
        home.automation.devices_lost(home.time);
        home.go_on();
        assert_eq!(home.answers(), [(1, false)], "nobody knows");
        home.name_sensor(was_saved.then_some(&state));
        assert_eq!(home.what_for(), was_saved.then_some(Use::Freezer));
    }
}

#[test]
fn an_automation_that_was_ended_does_not_come_back() {
    let watched = freezer_is_watched();
    let mut home = Home::with_sensor(Some(&watched));
    home.choose(1, None);
    let ended = home.kept.pop().unwrap();
    home.automation.devices_lost(home.time);
    home.name_sensor(Some(&ended));
    assert_eq!(home.what_for(), None, "it was saved, but nobody heard that");

    let mut home = Home::with_sensor(Some(&watched));
    home.choose(1, None);
    home.save(true);
    let ended = home.kept.pop().unwrap();
    assert_eq!(home.what_for(), None);
    home.automation.devices_lost(home.time);
    home.name_sensor(Some(&ended));
    assert_eq!(home.what_for(), None);
}

/// From the first cold value on, whatever becomes of the PC.
#[test]
fn a_freezer_that_was_cold_once_is_watched_after_a_power_cut() {
    let mut home = Home::with_sensor(None);
    home.sense(21_000);
    home.choose(1, Some(Use::Freezer));
    home.save(true);
    home.kept.clear();
    home.sense(COLD);
    let state = home.kept_once();
    home.sense(COLD);
    assert!(home.kept.is_empty(), "once is enough");

    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.remember(&state);
    home.name_bus(true);
    home.tell(ControlEvent::Complete);
    for _ in 0..=20 * 60 {
        home.sense(WARM);
    }
    let watched = home.sensors[&sensor()].watched;
    assert!(matches!(watched, Watched::Alert { .. }), "{watched:?}");
}

/// Another EvolOS has saved it, while the own watch goes on.
#[test]
fn what_somebody_else_knows_about_a_sensor_counts_here_too() {
    let mut other = Home::with_sensor(Some(&freezer_is_watched()));
    let request = AutomationRequest::Quiet {
        sensor: sensor(),
        is_quiet: true,
    };
    other.automation.chat(request, other.time);
    other.go_on();
    let state = other.kept.pop().unwrap();

    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.name_bus(true);
    home.tell(ControlEvent::Complete);
    home.sense(WARM);
    home.choose(1, Some(Use::Freezer));
    home.save(true);
    assert!(matches!(
        home.sensors[&sensor()].watched,
        Watched::Settling { .. }
    ));
    home.automation.devices_lost(home.time);
    home.unsaved = 0;
    home.tell(ControlEvent::Active(true));
    home.remember(&state);
    home.name_bus(true);
    home.tell(ControlEvent::Complete);
    home.sense(WARM);
    let sensor = &home.sensors[&sensor()];
    assert!(
        sensor.is_quiet && matches!(sensor.watched, Watched::Beyond { .. }),
        "{sensor:?}"
    );
}

#[test]
fn a_state_that_comes_late_takes_nothing_away() {
    let mut home = Home::with_sensor(None);
    home.choose(1, Some(Use::Fridge));
    home.save(true);
    home.remember(&freezer_is_watched());
    assert_eq!(home.what_for(), Some(Use::Fridge), "it was said later");
    let mut home = Home::with_sensor(None);
    home.remember(&freezer_is_watched());
    assert_eq!(home.what_for(), Some(Use::Freezer));
}

#[test]
fn a_freezer_that_thaws_is_told_without_another_event() {
    let mut home = Home::with_sensor(Some(&freezer_is_watched()));
    for _ in 0..=20 * 60 {
        home.sense(WARM);
    }
    assert_eq!(home.automation.look(home.time), Some(Note::Sensors(1)));
    let mut notes = Vec::new();
    // No chat, and nobody says anything any more. It must not stay awake for that.
    home.automation.chat_lost(home.time);
    for _ in 0..10 {
        let at = home.automation.deadline().unwrap();
        notes.extend(home.automation.look(at));
        assert!(home.automation.deadline().unwrap() > at);
    }
    assert_eq!(notes, [Note::Needs(1)]);
    home.connect_chat();
    let watched = home.sensors[&sensor()].watched;
    assert!(matches!(watched, Watched::Alert { .. }), "{watched:?}");
}

#[test]
fn every_choice_gets_one_answer_in_any_order() {
    let state = freezer_is_watched();
    let mut random = 0x9E37_79B9_u32;
    for _ in 0..300 {
        let mut home = Home::with_sensor(None);
        let mut asked = Vec::new();
        for step in 0..60 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match random >> 28 {
                0 => {
                    home.automation.devices_lost(home.time);
                    home.unsaved = 0;
                }
                1 => home.name_sensor(Some(&state)),
                2 => _ = home.tell(ControlEvent::Active(false)),
                3 => _ = home.tell(ControlEvent::Active(true)),
                4 => _ = home.remember(&state),
                5 => home.name_bus(false),
                6 => home.name_bus(true),
                7 | 8 => _ = home.save(random & 1 == 0),
                9 => _ = home.tell(ControlEvent::SensorGone(sensor())),
                10 | 11 => home.sense(WARM),
                kind => {
                    asked.push(step);
                    home.choose(step, (kind > 12).then_some(Use::Room));
                }
            }
        }
        home.automation.devices_lost(home.time);
        home.go_on();
        let mut answered: Vec<u32> = home.answers().iter().map(|(id, _)| *id).collect();
        answered.sort_unstable();
        assert_eq!(answered, asked);
    }
}

#[test]
fn a_yes_for_a_sensor_after_the_role_ended_changes_nothing_here() {
    let mut home = Home::with_sensor(None);
    home.choose(1, Some(Use::Freezer));
    home.tell(ControlEvent::Active(false));
    assert_eq!(home.save(true), None);
    assert_eq!((home.answers(), home.what_for()), (vec![(1, true)], None));
}

#[test]
fn a_new_chat_gets_no_yes_for_a_sensor_of_the_old_one() {
    let mut home = Home::with_sensor(None);
    home.choose(0, Some(Use::Freezer));
    home.connect_chat();
    home.heard.clear();
    home.save(true);
    assert!(home.answers().is_empty());
    assert_eq!(home.what_for(), Some(Use::Freezer), "but it is saved");
}

/// The same as for groups: nobody knows yet what is saved.
#[test]
fn what_sensors_are_for_is_not_replaced_before_it_is_known() {
    let state = freezer_is_watched();
    let mut home = Home::with_sensor(Some(&state));
    home.tell(ControlEvent::Active(false));
    home.sense(COLD);
    home.kept.clear();
    home.tell(ControlEvent::Active(true));
    assert_eq!(home.choose(5, Some(Use::Room)), Some(Note::NotSaved));
    assert!(home.kept.is_empty());
    home.remember(&state);
    assert_eq!(home.what_for(), Some(Use::Freezer));
    for kept in &home.kept {
        let next = Home::with_sensor(Some(kept));
        assert_eq!(next.what_for(), Some(Use::Freezer));
    }
}
