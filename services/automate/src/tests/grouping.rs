//! Groups, from what a person says until after a restart.

use evolos_protocol::{
    Group, MAX_GROUPS, MAX_MEMBERS, Member, TaskEvent, TaskRequest, Tells, Watched, in_parts,
};

use super::*;

const OPEN: Option<bool> = Some(false);
const CLOSED: Option<bool> = Some(true);
/// The things of [`id`].
const DEVICE: Member = Member::Device([7; 16]);

fn contact(name: &str, on: Option<bool>) -> DeviceThing {
    DeviceThing {
        kind: ThingKind::Contact,
        is_reached: on.is_some(),
        may_switch: false,
        ..output(name, on)
    }
}

fn other_device(on: Option<bool>) -> DeviceThing {
    let id = ThingId {
        owner: [8; 16],
        name: "gate".into(),
    };
    DeviceThing {
        id,
        ..contact("gate", on)
    }
}

fn group(name: &str, members: &[Member], tells: Tells) -> Group {
    Group {
        name: name.into(),
        members: members.into(),
        tells: Some(tells),
        turned: Vec::new(),
    }
}

fn windows(names: &[&str]) -> Group {
    let members: Vec<Member> = names.iter().map(|name| Member::Thing(id(name))).collect();
    group("Windows", &members, Tells::AfterAWhile)
}

impl Home {
    /// These contacts, all of them closed, and a lamp.
    fn with_contacts(names: &[&str], state: Option<&[u8]>) -> Home {
        let mut home = Home::empty();
        home.name_contacts(names, state);
        home.heard.clear();
        home
    }

    fn name_contacts(&mut self, names: &[&str], state: Option<&[u8]>) {
        self.automation.devices_connected(self.time);
        self.unsaved = 0;
        self.keeping.clear();
        self.tell(ControlEvent::Active(true));
        if let Some(state) = state {
            self.remember(state);
        }
        for name in names {
            self.tell(ControlEvent::Thing(contact(name, CLOSED)));
        }
        self.measure("lamp", Some(false));
        self.tell(ControlEvent::Complete);
    }

    fn contact(&mut self, name: &str, on: Option<bool>) {
        self.tell(ControlEvent::Thing(contact(name, on)));
    }

    fn save_group(&mut self, asked: u32, number: Option<u32>, group: &Group) -> Option<Note> {
        let mut note = None;
        for (data, last) in in_parts(group) {
            assert_eq!(note, None, "only the last part has an answer");
            let request = AutomationRequest::SaveGroup {
                id: asked,
                number,
                data,
                last,
            };
            note = self.automation.chat(request, self.time);
            self.go_on();
        }
        note
    }

    fn remove_group(&mut self, id: u32, number: u32) -> Option<Note> {
        let request = AutomationRequest::RemoveGroup { id, number };
        let note = self.automation.chat(request, self.time);
        self.go_on();
        note
    }

    /// The person made it, and it is saved.
    fn make_group(&mut self, group: &Group) -> u32 {
        assert_eq!(self.save_group(50, None, group), None);
        assert!(matches!(self.save(true), Some(Note::Groups(_))));
        assert_eq!(self.answers().last(), Some(&(50, true)));
        *self.groups.keys().last().unwrap()
    }

    /// Goes on while nothing happens but time.
    fn wait(&mut self, minutes: u64) -> Vec<Note> {
        let end = self.time + Duration::from_secs(minutes * 60);
        let mut notes = Vec::new();
        while let Some(at) = self.automation.deadline().filter(|at| *at <= end) {
            self.time = self.time.max(at);
            notes.extend(self.automation.look(self.time));
            self.go_on();
        }
        self.time = end;
        self.go_on();
        notes
    }

    fn watched(&self) -> Watched {
        self.groups[&1].watched
    }

    fn tasks(&mut self) -> Vec<String> {
        let mut tasks = Vec::new();
        while let Some(request) = self.automation.next_for_tasks() {
            tasks.push(match request {
                TaskRequest::Put(task) => format!("{}: {}", task.key, task.thing),
                TaskRequest::Close { key } => format!("{key} is over"),
            });
        }
        tasks
    }
}

#[test]
fn a_group_counts_once_it_is_saved_and_is_there_after_a_restart() {
    let mut home = Home::with_contacts(&["bath", "door"], None);
    let mut windows = windows(&["bath", "door"]);
    windows.turned = vec![id("door")];
    assert_eq!(home.save_group(1, None, &windows), None);
    let state = home.kept_once();
    assert_eq!(state[0], 3);
    assert!(home.answers().is_empty() && home.groups.is_empty());
    assert_eq!(home.save(true), Some(Note::Groups(1)));
    let is_told = |event: &AutomationEvent| matches!(event, AutomationEvent::Group { .. });
    let first = home.heard.iter().position(is_told).unwrap();
    let answer = AutomationEvent::Chosen { id: 1 };
    let chosen = home.heard.iter().position(|event| *event == answer);
    assert!(chosen > Some(first), "first the group, then the answer");
    assert_eq!(home.groups[&1].group, windows);

    let mut home = Home::with_contacts(&["bath", "door"], Some(&state));
    assert_eq!(home.groups[&1].group, windows);
    windows.name = "Doors".into();
    home.save_group(2, Some(1), &windows);
    home.save(true);
    assert_eq!(home.groups[&1].group.name, "Doors");
    home.kept.clear();
    home.remove_group(3, 1);
    let state = home.kept_once();
    home.save(true);
    assert_eq!(home.answers(), [(2, true), (3, true)]);
    assert!(home.groups.is_empty());

    // Its number is never used again.
    let mut home = Home::with_contacts(&["bath", "door"], Some(&state));
    assert_eq!(home.make_group(&windows), 2);
}

#[test]
fn what_could_not_be_saved_is_no_group() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.save_group(1, None, &windows(&["bath"]));
    assert_eq!(home.save(false), Some(Note::GroupNotSaved));
    assert_eq!(home.answers(), [(1, false)]);
    assert!(home.groups.is_empty());
    // The stick may have the first one, so its number is gone.
    home.save(true);
    assert_eq!(home.make_group(&windows(&["bath"])), 2);
}

#[test]
fn a_break_while_a_group_is_saved_leaves_what_was_saved() {
    for was_saved in [true, false] {
        let mut home = Home::with_contacts(&["bath"], None);
        home.save_group(1, None, &windows(&["bath"]));
        let state = home.kept.pop().unwrap();
        home.automation.devices_lost(home.time);
        home.go_on();
        assert_eq!(home.answers(), [(1, false)], "nobody knows");
        home.name_contacts(&["bath"], was_saved.then_some(&state));
        assert_eq!(home.groups.len(), usize::from(was_saved));

        // Everything comes again on the same channel, and an answer to the old state
        // comes late.
        home.save(true);
        home.save_group(2, None, &windows(&["bath"]));
        home.tell(ControlEvent::Away);
        home.save_group(3, None, &windows(&["bath"]));
        home.save(true);
        let answers = [(1, false), (2, false), (3, false)];
        assert_eq!(home.answers(), answers);
        assert_eq!(home.groups.len(), usize::from(was_saved));
    }
}

#[test]
fn the_storage_says_nothing_about_a_group() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.automation.look(home.time);
    home.save_group(1, None, &windows(&["bath"]));
    let notes = home.wait(2);
    assert!(notes.contains(&Note::GroupNotSaved), "{notes:?}");
    assert_eq!(home.answers(), [(1, false)]);
}

#[test]
fn sensors_and_groups_wait_in_one_queue() {
    let mut home = Home::with_contacts(&["bath"], None);
    let bath = windows(&["bath"]);
    let choose = |id| AutomationRequest::Choose {
        id,
        sensor: id_of_no_sensor(),
        what_for: None,
    };
    home.save_group(1, None, &bath);
    home.automation.chat(choose(2), home.time);
    home.go_on();
    assert_eq!(home.answers(), [(2, false)], "that is no sensor");
    home.save_group(3, Some(1), &bath);
    home.remove_group(4, 1);
    home.save(true);
    assert_eq!(
        home.answers(),
        [(2, false), (1, true), (3, true), (4, true)]
    );
    assert!(home.groups.is_empty());
}

fn id_of_no_sensor() -> ThingId {
    id("5F:temperature")
}

#[test]
fn who_cannot_save_refuses_a_group_at_once() {
    let mut watched = Home::with_contacts(&["bath"], None);
    watched.make_group(&windows(&["bath"]));
    let state = watched.kept.pop().unwrap();

    let mut passive = Home::with_contacts(&["bath"], Some(&state));
    assert_eq!(passive.groups.len(), 1);
    passive.tell(ControlEvent::Active(false));
    assert!(passive.groups.is_empty(), "the other EvolOS watches it");
    let mut foreign = Home::with_contacts(&["bath"], Some(&[STATE_FORM + 1]));
    let mut lost = Home::with_contacts(&["bath"], Some(&state));
    lost.automation.devices_lost(lost.time);
    for home in [&mut passive, &mut foreign, &mut lost] {
        home.kept.clear();
        let refused = Some(Note::GroupNotSaved);
        assert_eq!(home.save_group(4, None, &windows(&["bath"])), refused);
        assert_eq!(home.remove_group(5, 1), refused);
        assert_eq!(home.answers(), [(4, false), (5, false)]);
        assert!(home.kept.is_empty());
    }
    // Back again, it gives no number twice.
    passive.tell(ControlEvent::Active(true));
    assert_eq!(passive.make_group(&windows(&["bath"])), 2);
}

#[test]
fn what_makes_no_sense_gets_a_no_and_changes_nothing() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.make_group(&windows(&["bath"]));
    home.heard.clear();
    home.kept.clear();
    let mut turned = windows(&["lamp"]);
    turned.turned = vec![id("lamp")];
    let bad = [
        windows(&["bath", "attic"]),
        windows(&["bath", "bath"]),
        windows(&[]),
        turned,
        group("Other", &[Member::Device([6; 16])], Tells::Never),
        group("\u{7}", &[DEVICE], Tells::Never),
    ];
    let count = bad.len() as u32;
    for (asked, group) in (0..).zip(&bad) {
        assert_eq!(
            home.save_group(asked, None, group),
            Some(Note::GroupNotSaved)
        );
    }
    let garbage = AutomationRequest::SaveGroup {
        id: count,
        number: None,
        data: vec![0xFF; MAX_TEXT],
        last: true,
    };
    home.automation.chat(garbage, home.time);
    home.save_group(count + 1, Some(2), &windows(&["bath"]));
    home.remove_group(count + 2, 2);
    let answers: Vec<_> = (0..count + 3).map(|asked| (asked, false)).collect();
    assert_eq!(home.answers(), answers);
    assert!(home.kept.is_empty() && home.groups.len() == 1);
}

#[test]
fn a_flood_of_groups_has_an_end() {
    let mut home = Home::with_contacts(&["bath"], None);
    for asked in 0..1000 {
        home.save_group(asked, None, &windows(&["bath"]));
        if asked % 7 == 0 {
            home.save(true);
        }
    }
    home.save(true);
    assert_eq!(home.groups.len(), MAX_GROUPS);
    let yes = home.answers().iter().filter(|(_, is_yes)| *is_yes).count();
    assert_eq!((home.answers().len(), yes), (1000, MAX_GROUPS));
    let state = home.kept.pop().unwrap();
    let home = Home::with_contacts(&["bath"], Some(&state));
    assert_eq!(home.groups.len(), MAX_GROUPS);
}

/// From the first contact to the alert, its end and the log.
#[test]
fn a_window_in_a_device_that_came_later_is_watched() {
    let mut home = Home::with_contacts(&["bath"], None);
    let floor = group("Floor", &[DEVICE], Tells::AfterAWhile);
    home.make_group(&floor);
    home.contact("new", CLOSED);
    home.wait(1);
    home.contact("new", OPEN);
    let since = home.time;
    assert_eq!(home.watched(), Watched::Beyond { since });
    let notes = home.wait(16);
    assert!(notes.contains(&Note::GroupsNeed(1)), "{notes:?}");
    assert_eq!(home.watched(), Watched::Alert { since });
    home.contact("new", CLOSED);
    assert_eq!(home.wait(1), [Note::GroupsNeed(0)]);
    assert_eq!(home.watched(), Watched::Well);
}

#[test]
fn after_a_restart_time_begins_again() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.make_group(&windows(&["bath"]));
    home.contact("bath", OPEN);
    home.wait(16);
    assert!(matches!(home.watched(), Watched::Alert { .. }));
    let state = home.kept.pop().unwrap();

    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.remember(&state);
    assert!(
        matches!(home.watched(), Watched::Away { .. }),
        "not named yet"
    );
    home.contact("bath", OPEN);
    home.tell(ControlEvent::Complete);
    assert!(matches!(home.watched(), Watched::Beyond { .. }));
    home.wait(16);
    assert!(matches!(home.watched(), Watched::Alert { .. }));
    // But not after a short break of the line.
    home.automation.devices_lost(home.time);
    home.go_on();
    assert!(
        matches!(home.watched(), Watched::Alert { .. }),
        "not closed"
    );
    home.tell(ControlEvent::Active(true));
    home.remember(&state);
    home.contact("bath", OPEN);
    home.tell(ControlEvent::Complete);
    assert!(matches!(home.watched(), Watched::Alert { .. }));
}

/// A passive EvolOS knows no states, however long that takes.
#[test]
fn who_takes_over_after_hours_does_not_call_anything_silent() {
    let mut other = Home::with_contacts(&["bath"], None);
    other.make_group(&windows(&["bath"]));
    let state = other.kept.pop().unwrap();
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(false));
    home.contact("bath", None);
    home.tell(ControlEvent::Complete);
    assert!(
        home.wait(300)
            .iter()
            .all(|note| *note != Note::GroupsNeed(1))
    );
    home.heard.clear();
    home.tell(ControlEvent::Active(true));
    home.remember(&state);
    assert_eq!(home.watched(), Watched::New);
    home.contact("bath", CLOSED);
    assert_eq!(home.watched(), Watched::Well);
    home.contact("bath", None);
    home.wait(31);
    assert!(matches!(home.watched(), Watched::Silent { .. }));
}

#[test]
fn a_contact_that_is_not_reached_makes_a_task_until_it_is() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.tell(ControlEvent::Thing(other_device(CLOSED)));
    home.automation.tasks_connected();
    home.automation.tasks(TaskEvent::Ready);
    home.make_group(&windows(&["bath"]));
    home.contact("bath", None);
    home.wait(29);
    assert_eq!((home.watched(), home.tasks()), (Watched::Well, vec![]));
    home.wait(2);
    assert!(matches!(home.watched(), Watched::Silent { .. }));
    assert_eq!(home.tasks(), ["group/1/silent: Windows"]);
    home.contact("bath", CLOSED);
    home.wait(1);
    assert_eq!(home.watched(), Watched::Well);
    assert_eq!(home.tasks(), ["group/1/silent is over"]);

    // The lamp of the same device is not reached either, and nor is anything else.
    home.contact("bath", None);
    home.tell(ControlEvent::Thing(DeviceThing {
        is_reached: false,
        ..output("lamp", None)
    }));
    home.tell(ControlEvent::Thing(other_device(None)));
    home.wait(35);
    assert!(matches!(home.watched(), Watched::Away { .. }));
    assert_eq!(home.tasks(), ["away: "], "one cause for all");
}

#[test]
fn a_member_that_was_removed_makes_a_task() {
    let mut home = Home::with_contacts(&["bath", "door"], None);
    home.automation.tasks_connected();
    home.automation.tasks(TaskEvent::Ready);
    home.make_group(&windows(&["bath", "door"]));
    home.tell(ControlEvent::Gone(id("door")));
    assert_eq!(home.watched(), Watched::Gone, "at once");
    home.wait(1);
    assert_eq!(home.tasks(), ["group/1/gone: Windows"]);
    // The person can still give it another name, and then takes out what is gone.
    let mut changed = windows(&["bath", "door"]);
    changed.name = "Rooms".into();
    assert_eq!(home.save_group(1, Some(1), &changed), None);
    home.save(true);
    assert_eq!(home.watched(), Watched::Gone);
    home.save_group(2, Some(1), &windows(&["bath"]));
    home.save(true);
    assert_eq!(home.watched(), Watched::Well);
    home.wait(1);
    assert_eq!(home.tasks(), ["group/1/gone is over"]);

    // It was removed while EvolOS was off.
    let state = home.kept.pop().unwrap();
    let mut home = Home::with_contacts(&["door"], Some(&state));
    assert_eq!(home.watched(), Watched::Gone);
    home.contact("bath", CLOSED);
    assert_eq!(home.watched(), Watched::Well);
}

#[test]
fn a_sensor_in_a_group_is_not_gone_before_its_device_was_read() {
    let sensor = id_of_no_sensor();
    let measured = |time| evolos_protocol::DeviceSensor {
        id: id_of_no_sensor(),
        part: "HTS221".into(),
        is_certain: true,
        what: "temperature".into(),
        unit: "°C".into(),
        thousandths: Some(21_000),
        measured: Some(time),
        device: "balcony".into(),
        room: None,
        is_reached: true,
    };
    let bus = |is_accepted| ControlEvent::Bus {
        owner: sensor.owner,
        is_accepted,
    };
    let mut home = Home::with_contacts(&["bath"], None);
    let mixed = windows(&["5F:temperature", "bath"]);
    home.tell(bus(true));
    assert_eq!(home.save_group(1, None, &mixed), Some(Note::GroupNotSaved));
    home.tell(ControlEvent::Sensor(measured(home.time)));
    home.make_group(&mixed);
    assert_eq!(home.watched(), Watched::Well);
    let state = home.kept.pop().unwrap();

    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.remember(&state);
    home.tell(bus(true));
    home.contact("bath", CLOSED);
    home.tell(ControlEvent::Complete);
    assert_eq!(home.watched(), Watched::Well, "nobody knows yet");
    home.tell(ControlEvent::Sensor(measured(home.time)));
    home.tell(ControlEvent::SensorGone(sensor.clone()));
    assert_eq!(home.watched(), Watched::Gone);
    home.tell(ControlEvent::Sensor(measured(home.time)));
    assert_eq!(home.watched(), Watched::Well);
    home.tell(bus(false));
    assert_eq!(home.watched(), Watched::Gone);
}

/// The log is no place for names, and a chat that reads again gets no half group.
#[test]
fn a_long_group_is_told_as_a_whole_to_each_chat() {
    let names: Vec<String> = (0..MAX_MEMBERS).map(|at| format!("{at:0>24}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut home = Home::with_contacts(&names, None);
    home.make_group(&windows(&names));
    home.automation.chat_connected(home.time);
    let mut left = 0;
    while left < 5 {
        let event = home.automation.next_for_chat(home.time).unwrap();
        left += u32::from(matches!(event, AutomationEvent::Group { .. }));
    }
    assert!(home.automation.is_telling_group());
    // Everything changes meanwhile, but the rest of the group comes first.
    let event = ControlEvent::Thing(contact(names[0], OPEN));
    home.automation.devices(event, home.time);
    let next = home.automation.next_for_chat(home.time);
    assert!(matches!(next, Some(AutomationEvent::Group { .. })));
    home.connect_chat();
    assert_eq!(home.groups[&1].group.members.len(), MAX_MEMBERS);
    assert!(matches!(home.watched(), Watched::Beyond { .. }));
}

#[test]
fn every_group_request_gets_one_answer_in_any_order() {
    let mut other = Home::with_contacts(&["bath"], None);
    other.make_group(&windows(&["bath"]));
    let state = other.kept.pop().unwrap();
    let mut random = 0x9E37_79B9_u32;
    for _ in 0..300 {
        let mut home = Home::with_contacts(&["bath"], None);
        let mut asked = Vec::new();
        for step in 0..60 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match random >> 28 {
                0 => {
                    home.automation.devices_lost(home.time);
                    home.unsaved = 0;
                }
                1 => home.name_contacts(&["bath"], Some(&state)),
                2 => _ = home.tell(ControlEvent::Active(false)),
                3 => _ = home.tell(ControlEvent::Active(true)),
                4 => _ = home.remember(&state),
                5 => _ = home.tell(ControlEvent::Gone(id("bath"))),
                6 => home.contact("bath", OPEN),
                7 | 8 => _ = home.save(random & 1 == 0),
                9 => _ = home.tell(ControlEvent::Away),
                10 => _ = home.wait(2),
                kind => {
                    asked.push(step);
                    let number = (kind > 12).then_some(random & 3);
                    if kind == 11 {
                        home.remove_group(step, random & 3);
                    } else {
                        home.save_group(step, number, &windows(&["bath"]));
                    }
                }
            }
        }
        home.automation.devices_lost(home.time);
        home.go_on();
        let mut answered: Vec<u32> = home.answers().iter().map(|(id, _)| *id).collect();
        answered.sort_unstable();
        assert_eq!(answered, asked);
        // A new chat hears the same.
        let groups = home.groups.clone();
        home.connect_chat();
        assert_eq!(home.groups, groups);
    }
}

#[test]
fn the_log_never_has_the_name_of_a_group() {
    let mut home = Home::with_contacts(&["bath"], None);
    let mut notes = Vec::new();
    notes.extend(home.save_group(1, None, &windows(&["bath"])));
    notes.extend(home.save(true));
    notes.extend(home.save_group(2, None, &windows(&["attic"])));
    home.contact("bath", OPEN);
    notes.extend(home.wait(20));
    let lines: Vec<String> = notes.iter().map(|note| format!("{note}")).collect();
    for line in [
        "groups: 1",
        "a group was not saved",
        "groups that need a person: 1",
    ] {
        assert!(lines.iter().any(|one| one == line), "{lines:?}");
    }
    assert!(!lines.iter().any(|line| line.contains("Windows")));
}
