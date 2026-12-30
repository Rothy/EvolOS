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

    /// Goes on while nothing happens but time. Returns what the log says.
    fn wait(&mut self, minutes: u64) -> Vec<Note> {
        self.wait_seconds(minutes * 60)
    }

    fn wait_seconds(&mut self, seconds: u64) -> Vec<Note> {
        let end = self.time + Duration::from_secs(seconds);
        loop {
            let next = self.automation.deadline().into_iter();
            let next = next.chain(self.is_busy.then_some(self.time + Duration::from_secs(3)));
            let Some(at) = next.min().filter(|at| *at <= end) else {
                break;
            };
            self.time = self.time.max(at);
            self.look();
        }
        self.time = end;
        self.go_on();
        core::mem::take(&mut self.looked)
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
    quiet_and_busy(|| {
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
    });
}

#[test]
fn what_could_not_be_saved_is_no_group() {
    quiet_and_busy(|| {
        let mut home = Home::with_contacts(&["bath"], None);
        home.save_group(1, None, &windows(&["bath"]));
        assert_eq!(home.save(false), Some(Note::GroupNotSaved));
        assert_eq!(home.answers(), [(1, false)]);
        assert!(home.groups.is_empty());
        // The stick may have the first one, so its number is gone.
        home.save(true);
        assert_eq!(home.make_group(&windows(&["bath"])), 2);
    });
}

#[test]
fn a_break_while_a_group_is_saved_leaves_what_was_saved() {
    quiet_and_busy(|| {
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
    });
}

#[test]
fn the_storage_says_nothing_about_a_group() {
    quiet_and_busy(|| {
        let mut home = Home::with_contacts(&["bath"], None);
        home.automation.look(home.time);
        home.save_group(1, None, &windows(&["bath"]));
        let notes = home.wait(2);
        assert!(notes.contains(&Note::GroupNotSaved), "{notes:?}");
        assert_eq!(home.answers(), [(1, false)]);
    });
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
    quiet_and_busy(|| {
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
        passive.remember(&state);
        assert_eq!(passive.make_group(&windows(&["bath"])), 2);
    });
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
    quiet_and_busy(|| {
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
        let need = |notes: Vec<Note>| {
            let need = notes
                .iter()
                .rev()
                .find(|note| matches!(note, Note::GroupsNeed(_)));
            need.copied()
        };
        assert_eq!(need(home.wait(1)), Some(Note::GroupsNeed(0)));
        assert_eq!(home.watched(), Watched::Well);
    });
}

#[test]
fn after_a_restart_time_begins_again() {
    quiet_and_busy(|| {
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
    });
}

/// A passive EvolOS knows no states, however long that takes. That is no fault of a
/// device, and none of the network.
#[test]
fn who_takes_over_after_hours_does_not_call_anything_silent_or_away() {
    quiet_and_busy(|| {
        let mut other = Home::with_contacts(&["bath"], None);
        other.make_group(&windows(&["bath"]));
        let state = other.kept.pop().unwrap();
        for (devices, is_moved) in [(1, false), (2, false), (2, true)] {
            let mut home = Home::empty();
            home.automation.tasks_connected();
            home.automation.tasks(TaskEvent::Ready);
            home.automation.devices_connected(home.time);
            home.tell(ControlEvent::Active(false));
            let name = |home: &mut Home, on| {
                home.contact("bath", on);
                if devices == 2 {
                    home.tell(ControlEvent::Thing(other_device(on)));
                }
            };
            name(&mut home, None);
            home.tell(ControlEvent::Complete);
            let notes = home.wait(300);
            assert!(!notes.contains(&Note::GroupsNeed(1)));
            home.heard.clear();
            if is_moved {
                home.tell(ControlEvent::Away);
            }
            let since = home.time;
            home.tell(ControlEvent::Active(true));
            home.remember(&state);
            match home.watched() {
                Watched::New => {}
                Watched::Away { since: at } => assert!(at >= since, "{at:?}"),
                other => panic!("{other:?}"),
            }
            home.look();
            assert!(home.tasks().is_empty());
            name(&mut home, CLOSED);
            home.tell(ControlEvent::Complete);
            home.wait(1);
            assert_eq!(home.watched(), Watched::Well);
            assert!(home.tasks().is_empty());
            home.contact("bath", None);
            home.wait(31);
            assert!(matches!(home.watched(), Watched::Silent { .. }));
        }
    });
}

#[test]
fn a_contact_that_is_not_reached_makes_a_task_until_it_is() {
    quiet_and_busy(|| {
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
    });
}

#[test]
fn a_member_that_was_removed_makes_a_task() {
    quiet_and_busy(|| {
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
    });
}

#[test]
fn a_sensor_in_a_group_is_not_gone_before_its_device_was_read() {
    quiet_and_busy(|| {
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
        assert_eq!(home.watched(), Watched::New, "nobody knows yet");
        assert_eq!(home.tasks(), [""; 0]);
        home.tell(ControlEvent::Sensor(measured(home.time)));
        assert_eq!(home.watched(), Watched::Well);
        home.tell(ControlEvent::SensorGone(sensor.clone()));
        assert_eq!(home.watched(), Watched::Gone);
        home.tell(ControlEvent::Sensor(measured(home.time)));
        assert_eq!(home.watched(), Watched::Well);
        home.tell(bus(false));
        assert_eq!(home.watched(), Watched::Gone);
    });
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
    quiet_and_busy(|| {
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
    });
}

/// Whether anything is reached is noticed, however often Automation looks.
#[test]
fn a_lost_network_and_its_end_are_noticed() {
    quiet_and_busy(|| {
        let mut home = Home::with_contacts(&["bath"], None);
        home.tell(ControlEvent::Thing(other_device(CLOSED)));
        home.automation.tasks_connected();
        home.automation.tasks(TaskEvent::Ready);
        home.make_group(&windows(&["bath"]));
        let reach = |home: &mut Home, on| {
            home.contact("bath", on);
            home.tell(ControlEvent::Thing(DeviceThing {
                is_reached: on.is_some(),
                ..output("lamp", on)
            }));
            home.tell(ControlEvent::Thing(other_device(on)));
        };
        reach(&mut home, None);
        assert!(matches!(home.watched(), Watched::Away { .. }), "at once");
        home.wait(40);
        assert!(matches!(home.watched(), Watched::Away { .. }));
        assert_eq!(home.tasks(), ["away: "]);
        reach(&mut home, CLOSED);
        assert_eq!(home.watched(), Watched::Well, "at once");
        home.wait(1);
        assert_eq!(home.tasks(), ["away is over"]);
        home.contact("bath", None);
        home.wait(31);
        assert!(matches!(home.watched(), Watched::Silent { .. }));
        assert_eq!(home.tasks(), ["group/1/silent: Windows"]);
    });
}

/// The same channel, and the role comes back. Before the state is here, nobody knows
/// what was saved.
#[test]
fn what_is_saved_is_not_replaced_before_it_is_known() {
    quiet_and_busy(|| {
        let mut home = Home::with_contacts(&["bath", "door"], None);
        home.switch("lamp", true);
        for number in 1..=MAX_GROUPS as u32 {
            assert_eq!(home.make_group(&windows(&["bath"])), number);
        }
        let state = home.kept.pop().unwrap();
        home.tell(ControlEvent::Active(false));
        home.tell(ControlEvent::Gone(id("door")));
        home.kept.clear();
        home.heard.clear();
        home.unsaved = 0;
        home.tell(ControlEvent::Active(true));
        let refused = Some(Note::GroupNotSaved);
        assert_eq!(home.save_group(1, None, &windows(&["bath"])), refused);
        let parts: Vec<_> = state.chunks(MAX_TEXT).collect();
        assert!(parts.len() > 1);
        for (at, part) in parts.iter().enumerate() {
            let last = at + 1 == parts.len();
            assert_eq!(home.remove_group(2, 1), refused);
            home.tell(ControlEvent::State {
                data: part.to_vec(),
                last,
            });
            assert!(last || home.kept.is_empty(), "nothing else is there");
        }
        assert_eq!(home.groups.len(), MAX_GROUPS);
        assert!(home.answers().iter().all(|(_, is_yes)| !is_yes));
        home.wait(2);
        for kept in &home.kept {
            let next = Home::with_contacts(&["bath"], Some(kept));
            assert_eq!(next.groups.len(), MAX_GROUPS);
        }
        home.remove_group(3, 7);
        home.save(true);
        assert_eq!(home.answers().last(), Some(&(3, true)));
        assert_eq!(home.make_group(&windows(&["bath"])), MAX_GROUPS as u32 + 1);
    });
}

/// Device management says nothing if nothing was saved.
#[test]
fn if_no_state_comes_nothing_was_saved() {
    quiet_and_busy(|| {
        let bath = windows(&["bath"]);
        for has_news in [false, true] {
            let mut home = Home::with_contacts(&["bath"], None);
            home.tell(ControlEvent::Active(false));
            home.tell(ControlEvent::Active(true));
            assert!(home.save_group(1, None, &bath).is_some());
            if has_news {
                home.contact("bath", OPEN);
            } else {
                home.wait_seconds(4);
                assert!(home.save_group(2, None, &bath).is_some());
                home.wait_seconds(1);
            }
            home.make_group(&bath);
        }
    });
}

/// The stick was slow, and a person was faster.
#[test]
fn a_group_that_waits_never_takes_the_place_of_one_that_was_saved() {
    let mut other = Home::with_contacts(&["bath"], None);
    let mut saved = windows(&["bath"]);
    saved.name = "Saved".into();
    for _ in 0..MAX_GROUPS {
        other.make_group(&saved);
    }
    let full = other.kept.pop().unwrap();
    for asked in 47..50 {
        other.remove_group(asked, asked);
    }
    other.save(true);
    let with_room = other.kept.pop().unwrap();
    for (state, count) in [(full, MAX_GROUPS), (with_room, MAX_GROUPS - 3)] {
        let mut home = Home::with_contacts(&["bath"], None);
        for asked in 0..5 {
            assert_eq!(home.save_group(asked, None, &windows(&["bath"])), None);
        }
        home.remember(&state);
        home.save(true);
        assert!(home.answers().iter().all(|(_, is_yes)| !is_yes));
        assert_eq!(home.answers().len(), 5);
        assert_eq!(home.groups.len(), count);
        assert!(home.groups.values().all(|one| one.group == saved));
        let kept = home.kept.pop().unwrap();
        let next = Home::with_contacts(&["bath"], Some(&kept));
        assert_eq!(next.groups.len(), count, "it can still be read");
    }
}

/// It is saved, so the person hears a yes. But another EvolOS goes on with it.
#[test]
fn a_yes_after_the_role_ended_changes_nothing_here() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.make_group(&windows(&["bath"]));
    home.heard.clear();
    home.save_group(1, None, &windows(&["bath"]));
    home.remove_group(2, 1);
    home.tell(ControlEvent::Active(false));
    assert_eq!(home.save(true), None, "nothing is watched here");
    assert_eq!(home.answers(), [(1, true), (2, true)]);
    assert!(home.groups.is_empty());
    // The other EvolOS has ended all of them meanwhile.
    home.tell(ControlEvent::Active(true));
    home.remember(&[3, 0, 0, 0, 5]);
    assert!(home.groups.is_empty());
    assert_eq!(home.make_group(&windows(&["bath"])), 6);

    // What did not leave yet is not saved, and nobody waits a minute for that.
    home.heard.clear();
    let removed = AutomationRequest::RemoveGroup { id: 3, number: 6 };
    home.automation.chat(removed, home.time);
    home.tell(ControlEvent::Active(false));
    assert_eq!(home.answers(), [(3, false)]);

    // The word can also come after the role is back, and then the state counts.
    let mut home = Home::with_contacts(&["bath"], None);
    home.save_group(1, None, &windows(&["bath"]));
    home.tell(ControlEvent::Active(false));
    home.tell(ControlEvent::Active(true));
    home.remember(&[3, 0, 0, 0, 5]);
    home.save(true);
    assert!(home.groups.is_empty());
}

/// Each chat counts its requests from the same number.
#[test]
fn a_new_chat_gets_no_yes_of_the_old_one() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.save_group(0, None, &windows(&["bath"]));
    home.connect_chat();
    home.heard.clear();
    home.save_group(0, Some(1), &windows(&["attic"]));
    assert_eq!(home.answers(), [(0, false)]);
    home.save(true);
    assert_eq!(home.answers(), [(0, false)], "that was the other one");
    assert_eq!(home.groups.len(), 1, "but it is saved");
    home.save_group(1, Some(1), &windows(&["bath"]));
    home.connect_chat();
    home.heard.clear();
    home.automation.devices_lost(home.time);
    home.go_on();
    assert!(home.answers().is_empty());
}

fn measured(name: &str, time: Duration) -> evolos_protocol::DeviceSensor {
    evolos_protocol::DeviceSensor {
        id: id(name),
        part: "HTS221".into(),
        is_certain: true,
        what: "temperature".into(),
        unit: "°C".into(),
        thousandths: Some(21_000),
        measured: Some(time),
        device: "balcony".into(),
        room: None,
        is_reached: true,
    }
}

const BUS: ControlEvent = ControlEvent::Bus {
    owner: [7; 16],
    is_accepted: true,
};

/// Nobody says that it is gone, because it was removed while EvolOS was off.
#[test]
fn a_sensor_that_its_device_does_not_name_any_more_is_gone_after_a_while() {
    quiet_and_busy(|| {
        let mut home = Home::with_contacts(&["bath"], None);
        home.tell(BUS);
        for name in ["5F:temperature", "6C:pressure"] {
            home.tell(ControlEvent::Sensor(measured(name, home.time)));
        }
        home.make_group(&windows(&["5F:temperature", "6C:pressure", "bath"]));
        home.wait(1);
        assert_eq!(home.watched(), Watched::Well);
        let state = home.kept.pop().unwrap();

        let mut home = Home::empty();
        home.automation.tasks_connected();
        let key = "group/1/gone".into();
        let known = TaskEvent::Known {
            key,
            state: evolos_protocol::TaskState::Open,
        };
        home.automation.tasks(known);
        home.automation.tasks(TaskEvent::Ready);
        home.automation.devices_connected(home.time);
        home.tell(ControlEvent::Active(true));
        home.remember(&state);
        home.tell(BUS);
        home.contact("bath", CLOSED);
        home.tell(ControlEvent::Complete);
        // Its device is not read for long. That proves nothing.
        home.wait(60);
        assert_eq!(home.watched(), Watched::New);
        assert!(home.tasks().is_empty(), "a restart closes none");
        home.tell(ControlEvent::Sensor(measured("5F:temperature", home.time)));
        home.wait(60);
        assert_eq!(
            home.watched(),
            Watched::New,
            "the line broke after the first"
        );
        for _ in 0..3 {
            home.tell(ControlEvent::Sensor(measured("5F:temperature", home.time)));
            home.wait(5);
        }
        assert_eq!(home.watched(), Watched::Gone);
        assert!(home.tasks().is_empty(), "it is still the same task");
        home.tell(ControlEvent::Sensor(measured("6C:pressure", home.time)));
        home.wait(1);
        assert_eq!(home.watched(), Watched::Well);
        assert_eq!(home.tasks(), ["group/1/gone is over"]);
    });
}

#[test]
fn a_sensor_that_goes_while_its_group_is_saved_is_missing() {
    let mut home = Home::with_contacts(&["bath"], None);
    home.tell(BUS);
    home.tell(ControlEvent::Sensor(measured("5F:temperature", home.time)));
    home.save_group(1, None, &windows(&["5F:temperature", "bath"]));
    home.tell(ControlEvent::SensorGone(id("5F:temperature")));
    home.save(true);
    assert_eq!(home.watched(), Watched::Gone);
}

/// Device management in all its moods, with a stick that has what it said yes to. A
/// person changes only groups that they see, and each one gets a name of its own.
#[test]
fn every_yes_is_true_also_after_a_restart() {
    let mut random = 0x1234_5679_u32;
    let on_the_stick = |stick: &[u8]| -> BTreeMap<u32, String> {
        let saved = (!stick.is_empty()).then_some(stick);
        let home = Home::with_contacts(&["bath"], saved);
        assert_eq!(home.unreadable(), [], "nothing damaged");
        let all = home.groups.iter();
        all.map(|(number, one)| (*number, one.group.name.clone()))
            .collect()
    };
    let mut count = [0; 2];
    for round in 0..200 {
        IS_BUSY.set(round % 2 == 1);
        let mut home = Home::with_contacts(&["bath"], None);
        let mut stick: Vec<u8> = Vec::new();
        let mut is_active = true;
        // What each request wants: a number and a name, or none.
        let mut wants: BTreeMap<u32, (Option<u32>, Option<String>)> = BTreeMap::new();
        for step in 0..80 {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let kind = random >> 28;
            home.heard.clear();
            let ask = |home: &mut Home, wants: &mut BTreeMap<_, _>, step: u32| {
                let numbers: Vec<u32> = home.groups.keys().copied().collect();
                let number = numbers.get(random as usize >> 8 & 7).copied();
                let name = format!("G{round}/{step}");
                if let Some(number) = number.filter(|_| random & 0x40 == 0) {
                    wants.insert(step, (Some(number), None));
                    home.remove_group(step, number);
                } else {
                    wants.insert(step, (number, Some(name.clone())));
                    let mut group = windows(&["bath"]);
                    group.name = name;
                    home.save_group(step, number, &group);
                }
            };
            match kind {
                // A break, or EvolOS starts again.
                0 | 1 => {
                    if kind == 0 {
                        home = Home::empty();
                        wants.clear();
                    }
                    is_active = true;
                    let saved = stick.clone();
                    let saved = (!saved.is_empty()).then_some(&saved[..]);
                    home.name_contacts(&["bath"], saved);
                }
                // The role goes and comes back, and a person does not wait for the state.
                2 | 3 => {
                    if is_active {
                        home.tell(ControlEvent::Active(false));
                        home.tell(ControlEvent::Gone(id("bath")));
                        home.contact("bath", None);
                        // Nobody saves here what was on its way.
                        home.save(false);
                    }
                    ask(&mut home, &mut wants, 1000 + step);
                    if kind == 2 {
                        home.wait(1);
                    }
                    home.tell(ControlEvent::Active(true));
                    ask(&mut home, &mut wants, 2000 + step);
                    if !stick.is_empty() {
                        home.remember(&stick);
                    }
                    home.contact("bath", CLOSED);
                    is_active = true;
                }
                4 => home.connect_chat(),
                5..=8 => {
                    let is_saved = kind != 5;
                    let states = home.kept.len() - home.unsaved;
                    if is_saved && let Some(state) = home.kept[states..].last() {
                        stick = state.clone();
                    }
                    home.save(is_saved);
                }
                9 => _ = home.wait(1),
                _ => ask(&mut home, &mut wants, step),
            }
            let answers = home.answers();
            let known = on_the_stick(&stick);
            for (at, (asked, is_yes)) in answers.iter().enumerate() {
                let (number, name) = wants.remove(asked).expect("one answer for each");
                count[usize::from(*is_yes)] += 1;
                if !is_yes {
                    continue;
                }
                assert!((5..=8).contains(&kind), "only the stick can say yes");
                // One that was changed again in the same state only has the last name.
                let is_last = answers[at + 1..]
                    .iter()
                    .all(|(asked, is_yes)| !is_yes || number.is_none() || wants[asked].0 != number);
                match (number, &name) {
                    _ if !is_last => {}
                    (Some(number), name) => assert_eq!(known.get(&number), name.as_ref()),
                    (None, Some(name)) => assert!(known.values().any(|one| one == name)),
                    (None, None) => unreachable!(),
                }
            }
        }
        // In the end, all see the same.
        while home.unsaved > 0 {
            // One that it could not save never gets there.
            stick = home.kept.last().expect("it was sent").clone();
            home.save(true);
        }
        let seen = home.groups.iter();
        let seen: BTreeMap<u32, String> = seen
            .map(|(number, one)| (*number, one.group.name.clone()))
            .collect();
        assert_eq!(seen, on_the_stick(&stick));
    }
    IS_BUSY.set(false);
    assert!(count.iter().all(|one| *one > 500), "{count:?}");
}
