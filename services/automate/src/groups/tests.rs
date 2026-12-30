use std::{format, vec, vec::Vec};

use super::*;

fn at(minutes: u64) -> Duration {
    Duration::from_secs(minutes * 60)
}

fn second(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

fn id(owner: u8, name: &str) -> ThingId {
    ThingId {
        owner: [owner; 16],
        name: name.into(),
    }
}

/// The contact of a window, one for each device. It is on while the window is closed.
fn window(owner: u8) -> ThingId {
    id(owner, "window")
}

fn group(members: impl IntoIterator<Item = Member>, tells: Tells) -> Group {
    Group {
        name: "Downstairs".into(),
        members: members.into_iter().collect(),
        tells: Some(tells),
        turned: Vec::new(),
    }
}

fn windows(count: u8) -> impl Iterator<Item = Member> + Clone {
    (0..count).map(|owner| Member::Thing(window(owner)))
}

/// With a chat that always listens, and one group with the number 1.
struct Home {
    groups: Groups,
    chat: BTreeMap<u32, KnownGroup>,
    /// How many times the chat heard of a group.
    heard: usize,
}

impl Home {
    fn new(count: u8, group: Group) -> Home {
        let mut home = Home {
            groups: Groups::default(),
            chat: BTreeMap::new(),
            heard: 0,
        };
        for owner in 0..count {
            home.groups.learn(&window(owner), Some(true), None, at(0));
        }
        home.groups.complete();
        home.groups.set(1, Some(group));
        home
    }

    fn listen(&mut self, now: Duration) {
        let mut parts = Parts::default();
        while let Some(event) = self.groups.next_for_chat(now) {
            match event {
                AutomationEvent::Group { data, last } => {
                    if let Some(group) = parts.add::<KnownGroup>(&data, last) {
                        let group = group.unwrap();
                        self.heard += 1;
                        self.chat.insert(group.number, group);
                    }
                }
                AutomationEvent::GroupGone(number) => {
                    assert!(self.chat.remove(&number).is_some(), "the chat knew it");
                }
                other => panic!("{other:?}"),
            }
        }
    }

    fn measure(&mut self, owner: u8, is_closed: Option<bool>, now: Duration) {
        self.groups.learn(&window(owner), is_closed, None, now);
    }

    fn watched(&mut self, now: Duration) -> Watched {
        // Not only every ten seconds, so that a test can look at one moment.
        self.groups.look_at = None;
        self.groups.look(now);
        self.listen(now);
        self.chat[&1].watched
    }
}

const OPEN: Option<bool> = Some(false);
const CLOSED: Option<bool> = Some(true);

#[test]
fn a_window_that_stays_open_is_told_after_a_while_and_ends_by_itself() {
    let mut home = Home::new(2, group(windows(2), Tells::AfterAWhile));
    assert_eq!(home.watched(at(0)), Watched::Well);
    home.measure(1, OPEN, at(10));
    let since = at(10);
    assert_eq!(home.watched(at(10)), Watched::Beyond { since });
    assert_eq!(home.watched(at(25) - second(1)), Watched::Beyond { since });
    assert_eq!(home.watched(at(25)), Watched::Alert { since });
    home.measure(0, OPEN, at(30));
    assert_eq!(
        home.watched(at(60)),
        Watched::Alert { since },
        "the longest"
    );
    home.measure(1, CLOSED, at(60));
    let since = at(30);
    assert_eq!(home.watched(at(61)), Watched::Alert { since });
    home.measure(0, CLOSED, at(61));
    assert_eq!(home.watched(at(62)), Watched::Well);
}

#[test]
fn two_windows_one_after_the_other_are_no_alert() {
    let mut home = Home::new(2, group(windows(2), Tells::AfterAWhile));
    for (owner, minute) in [(0, 0), (1, 10)] {
        home.measure(owner, OPEN, at(minute));
        for minute in minute..minute + 10 {
            let watched = home.watched(at(minute) + second(5));
            assert!(matches!(watched, Watched::Beyond { .. }), "{watched:?}");
        }
        home.measure(owner, CLOSED, at(minute + 10));
    }
    assert_eq!(home.watched(at(21)), Watched::Well);
}

#[test]
fn at_once_means_the_first_value_and_no_trembling() {
    let mut home = Home::new(1, group(windows(1), Tells::AtOnce));
    let since = second(100);
    home.watched(second(99));
    for (time, value) in [(100, OPEN), (101, CLOSED), (102, OPEN), (103, CLOSED)] {
        home.measure(0, value, second(time));
        let watched = home.watched(second(time));
        assert_eq!(watched, Watched::Alert { since }, "{time}");
    }
    assert_eq!(home.heard, 2, "one alert");
    // It ends without another word from the device.
    let deadline = home.groups.deadline();
    assert_eq!(deadline, Some(second(105)));
    assert_eq!(home.watched(second(105)), Watched::Well);
    assert!(home.groups.deadline() > deadline, "it sleeps again");
}

#[test]
fn an_unknown_state_is_neither_open_nor_closed() {
    let mut home = Home::new(1, group(windows(1), Tells::AtOnce));
    home.measure(0, None, at(1));
    assert_eq!(home.watched(at(1)), Watched::Well, "not open");
    home.measure(0, OPEN, at(2));
    home.measure(0, None, at(3));
    let since = at(2);
    assert_eq!(
        home.watched(at(200)),
        Watched::Alert { since },
        "not closed"
    );

    // For a while, only what was measured counts.
    let mut home = Home::new(1, group(windows(1), Tells::AfterAWhile));
    home.measure(0, OPEN, at(1));
    home.measure(0, None, at(3));
    let since = at(1);
    assert_eq!(home.watched(at(20)), Watched::Beyond { since });
    let since = at(3);
    assert_eq!(home.watched(at(33)), Watched::Silent { since });
}

#[test]
fn a_contact_the_other_way_round_is_open_when_it_is_on() {
    let turned = Group {
        turned: vec![window(0)],
        ..group(windows(2), Tells::AtOnce)
    };
    let mut home = Home::new(2, turned);
    let since = at(0);
    assert_eq!(home.watched(at(1)), Watched::Alert { since });
    home.measure(0, Some(false), at(2));
    assert_eq!(home.watched(at(3)), Watched::Well);
    // A person turns it back.
    let group = group(windows(2), Tells::AtOnce);
    home.groups.set(1, Some(group));
    let since = at(2);
    assert_eq!(home.watched(at(3)), Watched::Alert { since });
}

#[test]
fn a_device_brings_its_contacts_also_later() {
    let mut home = Home::new(1, group([Member::Device([0; 16])], Tells::AtOnce));
    assert_eq!(home.watched(at(0)), Watched::Well);
    home.groups.learn(&id(0, "door"), OPEN, None, at(5));
    let since = at(5);
    assert_eq!(home.watched(at(5)), Watched::Alert { since });
    home.groups.learn(&id(1, "door"), OPEN, None, at(1));
    assert_eq!(
        home.watched(at(5)),
        Watched::Alert { since },
        "another device"
    );
    home.groups.forget(&id(0, "door"));
    assert_eq!(home.watched(at(6)), Watched::Well);
}

#[test]
fn a_contact_without_a_word_is_silent_unless_nothing_is_reached() {
    let mut home = Home::new(2, group(windows(2), Tells::AfterAWhile));
    home.measure(0, None, at(1));
    assert_eq!(home.watched(at(31) - second(1)), Watched::Well);
    let silent = Watched::Silent { since: at(1) };
    assert_eq!(home.watched(at(31)), silent);
    assert_eq!(home.groups.findings(at(31))[0].health.silent, Some(at(1)));
    home.measure(0, CLOSED, at(32));
    assert_eq!(home.watched(at(32)), Watched::Well);

    // The network fails for ten hours.
    for owner in 0..2 {
        home.measure(owner, None, at(40));
    }
    home.groups.reach(false, at(40));
    let away = Watched::Away { since: at(40) };
    assert_eq!(home.watched(at(640)), away);
    assert!(home.groups.findings(at(640))[0].health.silent.is_none());
    home.groups.reach(true, at(640));
    home.measure(0, CLOSED, at(640));
    assert_eq!(home.watched(at(669)), Watched::Well);
    let silent = Watched::Silent { since: at(40) };
    assert_eq!(
        home.watched(at(670)),
        silent,
        "the other one never came back"
    );
}

#[test]
fn a_group_is_new_until_each_contact_was_measured() {
    let mut home = Home::new(1, group(windows(2), Tells::AfterAWhile));
    home.measure(1, None, at(0));
    assert_eq!(home.watched(at(0)), Watched::New);
    let since = at(0);
    assert_eq!(home.watched(at(30)), Watched::Silent { since });
    home.measure(1, CLOSED, at(31));
    assert_eq!(home.watched(at(31)), Watched::Well);
}

#[test]
fn what_counts_most_is_shown_and_nothing_else_is_lost() {
    let mut health = Health {
        alert: Some(at(1)),
        away: Some(at(2)),
        silent: Some(at(3)),
        beyond: Some(at(4)),
        is_new: true,
        is_seen: false,
    };
    let alert = Watched::Alert { since: at(1) };
    assert_eq!(health.watched(true), alert);
    health.alert = None;
    assert_eq!(health.watched(true), Watched::Gone);
    assert_eq!(health.watched(false), Watched::Away { since: at(2) });
    health.away = None;
    assert_eq!(health.watched(false), Watched::Silent { since: at(3) });
    health.silent = None;
    assert_eq!(health.watched(false), Watched::Beyond { since: at(4) });
    health.beyond = None;
    assert_eq!(health.watched(false), Watched::New);
    assert_eq!(Health::default().watched(false), Watched::Well);
}

#[test]
fn nobody_hears_of_a_group_without_an_answer() {
    for tells in [None, Some(Tells::Never)] {
        let quiet = Group {
            tells,
            ..group(windows(2), Tells::Never)
        };
        let mut home = Home::new(1, quiet);
        home.groups.check_members(|_| false, |_| Presence::Gone);
        home.measure(0, OPEN, at(0));
        assert_eq!(home.watched(at(100)), Watched::Well);
        assert_eq!(home.groups.deadline(), None, "nothing to wake up for");
        assert!(home.groups.findings(at(100)).is_empty());
        assert_eq!(home.heard, 1);
    }
}

#[test]
fn a_change_that_changes_nothing_is_not_told() {
    let mut home = Home::new(2, group(windows(2), Tells::AfterAWhile));
    home.watched(at(0));
    home.measure(0, OPEN, at(1));
    for time in 60..60 + 600 {
        home.measure(1, CLOSED, second(time));
        home.watched(second(time));
    }
    assert_eq!(home.heard, 2);
    home.groups.chat_connected();
    home.chat.clear();
    home.watched(at(12));
    assert_eq!(home.heard, 3, "a new chat hears all");
}

#[test]
fn a_group_leaves_as_a_whole_and_its_end_comes_after_that() {
    let many = (0..MAX_MEMBERS).map(|number| Member::Thing(id(0, &format!("{number:0>24}"))));
    let mut home = Home::new(1, group(many, Tells::Never));
    let first = home.groups.next_for_chat(at(0));
    assert!(matches!(
        first,
        Some(AutomationEvent::Group { last: false, .. })
    ));
    // It ends, and another one comes, while the first one is on its way.
    home.groups.set(2, Some(group(windows(1), Tells::Never)));
    home.groups.set(1, None);
    let mut parts = 1;
    while home.groups.is_telling() {
        parts += 1;
        let part = home.groups.next_for_chat(at(0));
        let Some(AutomationEvent::Group { last, .. }) = part else {
            panic!("{part:?}");
        };
        assert_eq!(last, !home.groups.is_telling());
    }
    assert!(parts > 10);
    let gone = home.groups.next_for_chat(at(0));
    assert_eq!(gone, Some(AutomationEvent::GroupGone(1)));
    home.listen(at(0));
    assert_eq!(home.chat.keys().collect::<Vec<_>>(), [&2]);

    // Changed and removed before the chat heard of the change.
    home.groups.set(2, Some(group(windows(1), Tells::AtOnce)));
    home.groups.set(2, None);
    home.listen(at(0));
    assert!(home.chat.is_empty());
    // What the chat never knew is not taken away.
    home.groups.set(3, Some(group(windows(1), Tells::AtOnce)));
    home.groups.set(3, None);
    home.listen(at(0));

    // A new chat never gets the rest of an old group.
    let long = (0..200).map(|number| Member::Thing(id(0, &format!("{number:0>24}"))));
    home.groups.set(4, Some(group(long, Tells::Never)));
    home.groups.next_for_chat(at(0));
    home.groups.chat_lost();
    home.groups.chat_connected();
    home.listen(at(0));
    assert_eq!(home.chat[&4].group.members.len(), 200);
}

type Change = fn(&mut Group);

/// All that a cell can send that took over the chat.
#[test]
fn only_what_a_person_can_say_becomes_a_group() {
    let mut home = Home::new(3, group(windows(1), Tells::Never));
    let good = || group(windows(3), Tells::AtOnce);
    let mut check = |number, group| {
        let all = home.groups.known();
        let is_there = |member: &Member| windows(3).any(|one| one == *member);
        home.groups.check(number, group, all, is_there)
    };
    let mut named = good();
    named.name = "  Oben \u{e4} ".into();
    named.turned = vec![window(2), window(0)];
    let (number, saved) = check(Some(1), named).unwrap();
    assert_eq!((number, saved.name.as_str()), (1, "Oben \u{e4}"));
    assert_eq!(saved.turned, [window(0), window(2)]);

    let bad: [(&str, Change); 13] = [
        ("no name", |one| one.name = " \t ".into()),
        ("long", |one| one.name = "x".repeat(MAX_GROUP_NAME + 1)),
        ("control", |one| one.name = "a\u{1b}[2J".into()),
        ("control", |one| one.name = "a\u{85}b".into()),
        ("empty", |one| one.members.clear()),
        ("order", |one| one.members.reverse()),
        ("twice", |one| one.members.insert(0, one.members[0].clone())),
        ("unknown", |one| one.members.push(Member::Thing(window(9)))),
        ("unknown", |one| one.members.push(Member::Device([9; 16]))),
        ("long", |one| {
            let long = Member::Thing(id(1, &"x".repeat(MAX_NAME + 1)));
            one.members = vec![long];
        }),
        ("not in it", |one| {
            one.members.pop();
            one.turned = vec![window(2)];
        }),
        ("no contact", |one| {
            one.members = vec![Member::Device([0; 16])];
            one.turned = vec![id(0, "lamp")];
        }),
        ("twice", |one| one.turned = vec![window(1), window(1)]),
    ];
    for (why, change) in bad {
        let mut group = good();
        change(&mut group);
        assert!(check(None, group).is_none(), "{why}");
    }
    assert!(check(Some(2), good()).is_none(), "no such group");
    assert_eq!(check(None, good()).unwrap().0, 2, "a no uses no number");
    assert_eq!(check(None, good()).unwrap().0, 3);
}

#[test]
fn what_is_gone_can_stay_in_a_group_but_not_come_into_another() {
    let mut turned = group(windows(2), Tells::AtOnce);
    turned.turned = vec![window(1)];
    let mut home = Home::new(1, turned.clone());
    let all = home.groups.known();
    let renamed = Group {
        name: "Upstairs".into(),
        ..turned
    };
    let is_there = |member: &Member| *member == Member::Thing(window(0));
    let mut check = |number| {
        let all = all.clone();
        home.groups.check(number, renamed.clone(), all, is_there)
    };
    assert!(check(Some(1)).is_some());
    assert!(check(None).is_none());
}

#[test]
fn there_is_an_end_to_groups_members_and_numbers() {
    let mut home = Home::new(1, group(windows(1), Tells::Never));
    home.groups.set(1, None);
    let one = || group(windows(1), Tells::Never);
    let is_there = |_: &Member| true;
    for number in 1..=MAX_GROUPS as u32 {
        let all = home.groups.known();
        let (given, group) = home.groups.check(None, one(), all, is_there).unwrap();
        assert_eq!(given, number);
        home.groups.set(given, Some(group));
    }
    let all = home.groups.known();
    assert!(
        home.groups
            .check(None, one(), all.clone(), is_there)
            .is_none()
    );
    assert!(home.groups.check(Some(3), one(), all, is_there).is_some());

    // The members of all groups count together.
    let many = |count| {
        let all = (0..count).map(|number| Member::Thing(id(0, &format!("{number:0>4}"))));
        group(all, Tells::Never)
    };
    let mut groups = Groups::default();
    let all = Numbered::from([(1, one())]);
    groups.remember(all.clone(), 1);
    let checked = groups.check(None, many(MAX_MEMBERS), all.clone(), is_there);
    assert!(checked.is_none());
    let checked = groups.check(Some(1), many(MAX_MEMBERS), all.clone(), is_there);
    assert!(checked.is_some(), "it takes the place of the old one");
    assert!(
        groups
            .check(None, many(MAX_MEMBERS - 1), all, is_there)
            .is_some()
    );
    let mut turned = many(MOST_TURNED + 1);
    for member in &turned.members {
        if let Member::Thing(id) = member {
            groups.learn(id, CLOSED, None, at(0));
            turned.turned.push(id.clone());
        }
    }
    let mut check = |group| groups.check(None, group, Numbered::new(), is_there);
    assert!(check(turned.clone()).is_none());
    turned.turned.pop();
    assert!(check(turned).is_some());

    // The last number of all was given.
    groups.remember(Numbered::new(), u32::MAX);
    let checked = groups.check(None, one(), Numbered::new(), is_there);
    assert!(checked.is_none());
}

#[test]
fn a_request_that_never_ended_does_not_harm_the_next_one() {
    let long = (0..100).map(|number| Member::Thing(id(0, &format!("{number:0>24}"))));
    let group = group(long, Tells::Never);
    let parts = in_parts(&group);
    let mut groups = Groups::default();
    let mut send = |asked, parts: &[(Vec<u8>, bool)]| {
        let whole = parts
            .iter()
            .map(|(data, last)| groups.receive(asked, None, data, *last));
        whole.last().flatten()
    };
    assert!(send(1, &parts[..2]).is_none());
    let rest = send(2, &parts[2..]);
    assert!(rest.is_some_and(|rest| rest != Ok(group.clone())));
    assert!(send(3, &parts[..3]).is_none());
    assert_eq!(send(4, &parts), Some(Ok(group)));
    assert_eq!(send(5, &[(vec![0xFF; 700], true)]), Some(Err(())));
}

#[test]
fn a_member_that_is_gone_is_noticed_and_can_come_back() {
    let sensor = id(0, "5F:temperature");
    let members = [
        Member::Thing(sensor.clone()),
        Member::Thing(window(0)),
        Member::Thing(window(1)),
    ];
    let mut home = Home::new(2, group(members, Tells::AfterAWhile));
    home.groups.check_members(|_| false, |_| Presence::There);
    assert_eq!(home.watched(at(0)), Watched::Well);
    let without = |member: &Member| match *member == Member::Thing(window(1)) {
        true => Presence::Gone,
        false => Presence::There,
    };
    home.groups.check_members(|_| false, without);
    assert_eq!(home.watched(at(0)), Watched::Gone);
    assert!(home.groups.findings(at(0))[0].is_gone);
    home.groups.check_members(|_| false, |_| Presence::There);
    assert_eq!(home.watched(at(0)), Watched::Well);

    // Its device is still there, so only the one who heard of it knows.
    home.groups.sensor(&sensor, false);
    assert!(home.groups.is_unchecked());
    home.groups.check_members(|_| false, |_| Presence::There);
    assert_eq!(home.watched(at(0)), Watched::Gone);
    home.groups.sensor(&sensor, true);
    home.groups.check_members(|_| false, |_| Presence::There);
    assert_eq!(home.watched(at(0)), Watched::Well);
    // One that no group has takes no memory.
    home.groups.sensor(&id(0, "6C:pressure"), false);
    home.groups.check_members(|_| false, |_| Presence::There);
    assert!(home.groups.ended.is_empty());
}

#[test]
fn how_many_groups_need_a_person_is_said_once() {
    let mut home = Home::new(1, group(windows(1), Tells::AfterAWhile));
    home.measure(0, OPEN, at(0));
    assert_eq!(home.groups.look(at(14)), None);
    assert_eq!(home.groups.look(at(15)), Some(1));
    assert_eq!(home.groups.look(at(16)), None);
    home.groups.set(1, None);
    assert!(
        home.groups.deadline().is_some(),
        "the log does not know it yet"
    );
    assert_eq!(home.groups.look(at(17)), Some(0));
    assert_eq!(home.groups.deadline(), None);
}

/// Whoever looks at an alert must not take it for a new one.
#[test]
fn an_alert_keeps_its_beginning_until_the_window_is_closed() {
    let mut home = Home::new(1, group(windows(1), Tells::AtOnce));
    home.measure(0, OPEN, at(1));
    let since = at(1);
    assert_eq!(home.watched(at(5)), Watched::Alert { since });
    home.measure(0, None, at(6));
    assert_eq!(home.watched(at(40)), Watched::Alert { since });
    home.measure(0, OPEN, at(46));
    assert_eq!(home.watched(at(46)), Watched::Alert { since });
    home.measure(0, CLOSED, at(47));
    home.measure(0, OPEN, at(48));
    let since = at(48);
    assert_eq!(home.watched(at(48)), Watched::Alert { since });
}

#[test]
fn two_windows_that_close_one_after_the_other_end_the_alert_at_once() {
    let mut home = Home::new(2, group(windows(2), Tells::AtOnce));
    for owner in 0..2 {
        home.measure(owner, OPEN, second(10));
    }
    home.groups.look(second(10));
    home.measure(0, CLOSED, second(100));
    home.measure(1, CLOSED, second(101));
    home.groups.look(second(101));
    for _ in 0..2 {
        let next = home.groups.deadline().unwrap();
        home.groups.look(next);
        home.listen(next);
    }
    assert_eq!(home.groups.deadline(), Some(second(113)));
    assert_eq!(home.chat[&1].watched, Watched::Well);
}
