//! Nets and their devices, from what a person says until after a restart.

use evolos_protocol::{Joins, MAX_DEVICES, MAX_NETS, Tag, in_parts};

use super::*;

const DEVICE: [u8; 16] = [7; 16];

fn tag(text: &str) -> Tag {
    Tag::read(text).unwrap()
}

pub fn device(owner: u8, tags: &[&str]) -> NetDevice {
    NetDevice {
        owner: [owner; 16],
        name: format!("board {owner}"),
        tags: tags.iter().map(|text| tag(text)).collect(),
    }
}

pub fn kitchen() -> Net {
    Net {
        name: "Kitchen".into(),
        joins: Joins::Tagged([tag("Room: Kitchen")].into()),
        ..Net::default()
    }
}

impl Home {
    /// A new channel, on which this state and these outputs come, all of them off.
    pub fn restart(state: Option<&[u8]>, names: &[&str]) -> Home {
        let things: Vec<_> = names.iter().map(|name| (*name, OFF)).collect();
        let mut home = Home::another(state, &things);
        home.heard.clear();
        home
    }

    pub fn ask(&mut self, request: AutomationRequest) -> Option<Note> {
        let note = self.automation.chat(request, self.time);
        self.go_on();
        note
    }

    pub fn save_net(&mut self, id: u32, number: Option<u32>, net: &Net) -> Option<Note> {
        let mut note = None;
        for (data, last) in in_parts(net) {
            assert_eq!(note, None, "only the last part has an answer");
            note = self.ask(AutomationRequest::SaveNet {
                id,
                number,
                data,
                last,
            });
        }
        note
    }

    pub fn remove_net(&mut self, id: u32, number: u32) -> Option<Note> {
        self.ask(AutomationRequest::RemoveNet { id, number })
    }

    /// A person made it, and it is saved.
    pub fn make_net(&mut self, net: &Net) -> u32 {
        assert_eq!(self.save_net(60, None, net), None);
        assert!(matches!(self.save(true), Some(Note::Nets(..))));
        assert_eq!(self.answers().last(), Some(&(60, true)));
        *self.nets.keys().last().unwrap()
    }
}

#[test]
fn there_is_one_net_that_nobody_has_to_save() {
    quiet_and_busy(|| {
        let mut home = Home::with(&["light"]);
        assert_eq!(home.nets, BTreeMap::from([(1, Net::default())]));
        assert_eq!(home.kept, Vec::<Vec<u8>>::new());
        home.switch("light", true);
        assert_eq!(home.kept.pop().unwrap()[0], 1, "as before there were nets");
        assert_eq!(home.remove_net(1, 1), Some(Note::NetNotSaved));
        assert_eq!(home.answers(), [(1, false)]);
        // The same again is nothing to save, but it is an answer.
        home.kept.clear();
        home.save_net(2, Some(1), &Net::default());
        assert_eq!(home.kept_once()[0], 1);
        home.save(true);
        assert_eq!(home.answers(), [(1, false), (2, true)]);
    });
}

#[test]
fn a_net_counts_once_it_is_saved_and_is_there_after_a_restart() {
    quiet_and_busy(|| {
        let mut home = Home::with(&["light"]);
        let mut net = kitchen();
        net.name = " Kitchen ".into();
        net.put(DEVICE, true, &[]);
        // Nobody knows this one now. It is only away.
        net.put([9; 16], true, &[]);
        assert_eq!(home.save_net(1, None, &net), None);
        let state = home.kept_once();
        assert_eq!(state[0], 4, "an older EvolOS can read it");
        assert!(home.answers().is_empty() && home.nets.len() == 1);
        assert_eq!(home.save(true), Some(Note::Nets(2, 0)));
        let told = |event: &AutomationEvent| matches!(event, AutomationEvent::Net { .. });
        let told = home.heard.iter().rposition(told).unwrap();
        let answer = AutomationEvent::Chosen { id: 1 };
        let answer = home.heard.iter().position(|event| *event == answer);
        assert!(answer > Some(told), "first the net, then the answer");
        net.name = "Kitchen".into();
        assert_eq!(home.nets[&2], net);

        let mut home = Home::restart(Some(&state), &["light"]);
        assert_eq!(home.nets[&2], net);
        home.remove_net(2, 1);
        home.save(true);
        assert_eq!(home.nets.keys().collect::<Vec<_>>(), [&2]);
        assert_eq!(home.remove_net(3, 2), Some(Note::NetNotSaved), "the last");
        let state = home.kept.pop().unwrap();

        // The first one does not come back, and no number comes twice.
        let mut home = Home::restart(Some(&state), &["light"]);
        assert_eq!(home.nets.keys().collect::<Vec<_>>(), [&2]);
        assert_eq!(home.make_net(&Net::default()), 3);
        home.remove_net(4, 3);
        home.save(true);
        let state = home.kept.pop().unwrap();
        let mut home = Home::restart(Some(&state), &["light"]);
        assert_eq!(home.make_net(&Net::default()), 4);
    });
}

#[test]
fn what_could_not_be_saved_is_no_net() {
    quiet_and_busy(|| {
        let mut home = Home::with(&["light"]);
        home.save_net(1, None, &kitchen());
        assert_eq!(home.save(false), Some(Note::NetNotSaved));
        assert_eq!((home.answers(), home.nets.len()), (vec![(1, false)], 1));
        home.save(true);
        assert_eq!(home.make_net(&kitchen()), 3, "the stick may have the first");
    });
}

#[test]
fn who_cannot_save_refuses_a_net_at_once() {
    let mut home = Home::with(&["light"]);
    home.make_net(&kitchen());
    let state = home.kept.pop().unwrap();
    let mut passive = Home::restart(Some(&state), &["light"]);
    passive.tell(ControlEvent::Active(false));
    assert_eq!(passive.nets, BTreeMap::from([(1, Net::default())]));
    let mut foreign = Home::restart(Some(&[STATE_FORM + 1]), &["light"]);
    let mut lost = Home::restart(Some(&state), &["light"]);
    lost.automation.devices_lost(lost.time);
    lost.go_on();
    assert_eq!(lost.nets.len(), 2, "it only waits");
    for home in [&mut passive, &mut foreign, &mut lost] {
        home.kept.clear();
        home.heard.clear();
        assert_eq!(home.save_net(4, None, &kitchen()), Some(Note::NetNotSaved));
        assert_eq!(home.remove_net(5, 1), Some(Note::NetNotSaved));
        assert_eq!(home.answers(), [(4, false), (5, false)]);
        assert!(home.kept.is_empty());
    }
    passive.tell(ControlEvent::Active(true));
    passive.remember(&state);
    assert_eq!(passive.nets[&2], kitchen());
}

#[test]
fn a_net_without_sense_gets_a_no() {
    let mut home = Home::with(&["light"]);
    let named = |name: &str| Net {
        name: name.into(),
        ..Net::default()
    };
    let mut both = Net::default();
    (both.with, both.without) = ([[1; 16]].into(), [[1; 16]].into());
    let bad = [named(""), named("  "), named("a\u{7}b"), both];
    for (asked, net) in (0..).zip(&bad) {
        assert_eq!(home.save_net(asked, None, net), Some(Note::NetNotSaved));
    }
    home.save_net(4, Some(2), &kitchen());
    let garbage = AutomationRequest::SaveNet {
        id: 5,
        number: None,
        data: vec![0xFF; MAX_TEXT],
        last: true,
    };
    home.ask(garbage);
    let all: Vec<_> = (0..6).map(|asked| (asked, false)).collect();
    assert_eq!(home.answers(), all);
    assert!(home.kept.is_empty() && home.nets.len() == 1);
}

/// It has more parts than any other, and a slow chat still gets it in one piece.
#[test]
fn the_longest_net_is_told_as_a_whole() {
    let mut home = Home::with(&["light"]);
    let mut net = kitchen();
    for number in 0..MAX_DEVICES as u16 {
        let mut owner = [0; 16];
        owner[..2].copy_from_slice(&number.to_be_bytes());
        net.put(owner, true, &[]);
    }
    assert_eq!(home.make_net(&net), 2);
    assert_eq!(home.nets[&2], net);
    home.automation.chat_connected(home.time);
    let mut parts = 0;
    while let Some(event) = home.automation.next_for_chat(home.time) {
        parts += usize::from(home.automation.is_telling_group());
        assert!(
            !home.automation.is_telling_group() || matches!(event, AutomationEvent::Net { .. })
        );
    }
    assert!(parts >= 10, "{parts}");
    let state = home.kept.pop().unwrap();
    assert_eq!(Home::restart(Some(&state), &["light"]).nets[&2], net);
}

#[test]
fn a_flood_of_nets_has_an_end() {
    let mut home = Home::with(&["light"]);
    for asked in 0..300 {
        home.save_net(asked, None, &kitchen());
        if asked % 7 == 0 {
            home.save(true);
        }
    }
    home.save(true);
    assert_eq!(home.nets.len(), MAX_NETS);
    let yes = home.answers().iter().filter(|(_, is_yes)| *is_yes).count();
    assert_eq!((home.answers().len(), yes), (300, MAX_NETS - 1));
}

/// The bytes of what a person said are counted. A long net can leave no room, and what was
/// there before stays.
#[test]
fn what_has_no_room_gets_a_no_and_nothing_is_lost() {
    let mut home = Home::with(&["light"]);
    let mut long = kitchen();
    for number in 0..MAX_DEVICES as u16 {
        let mut owner = [1; 16];
        owner[..2].copy_from_slice(&number.to_be_bytes());
        long.put(owner, true, &[]);
    }
    for _ in 0..MAX_NETS {
        home.save_net(1, None, &long);
        home.save(true);
    }
    let count = home.nets.len();
    assert!((4..=6).contains(&count), "8 KB each: {count}");
    let state = home.kept.last().unwrap().clone();
    assert!(state.len() <= 44_000);
    let mut home = Home::restart(Some(&state), &["light"]);
    assert_eq!(home.nets.len(), count);
    // Shorter is always possible.
    home.save_net(2, Some(2), &kitchen());
    home.save(true);
    assert_eq!(home.answers(), [(2, true)]);
    assert_eq!(home.nets[&2], kitchen());
}

#[test]
fn devices_follow_from_their_things_if_nobody_names_them() {
    quiet_and_busy(|| {
        let mut home = Home::with(&["light"]);
        let garden = NetDevice {
            owner: DEVICE,
            name: "balcony".into(),
            tags: [tag("Room: Garden")].into(),
        };
        let expected = BTreeMap::from([(DEVICE, garden.clone())]);
        assert_eq!(home.devices, expected);
        let mut moved = output("light", OFF);
        moved.room = None;
        home.tell(ControlEvent::Thing(moved));
        assert_eq!(home.devices[&DEVICE].tags, []);

        // While everything comes again, the old ones stay.
        home.automation.devices_connected(home.time);
        home.tell(ControlEvent::Active(true));
        assert_eq!(home.devices.len(), 1);
        home.tell(ControlEvent::Complete);
        assert!(home.devices.is_empty());
        home.measure("light", OFF);
        assert_eq!(home.devices, expected);
        home.connect_chat();
        assert_eq!(home.devices, expected);
        home.tell(ControlEvent::Gone(id("light")));
        assert!(home.devices.is_empty());
    });
}

#[test]
fn devices_that_are_named_need_nothing_connected() {
    quiet_and_busy(|| {
        let mut home = Home::empty();
        home.automation.devices_connected(home.time);
        home.tell(ControlEvent::Active(true));
        home.tell(ControlEvent::Device(device(1, &["Room: Kitchen"])));
        home.tell(ControlEvent::Device(device(2, &["new"])));
        home.measure("light", OFF);
        home.tell(ControlEvent::Complete);
        let owners = |home: &Home| {
            home.devices
                .keys()
                .map(|owner| owner[0])
                .collect::<Vec<_>>()
        };
        assert_eq!(owners(&home), [1, 2], "nothing is guessed");
        home.tell(ControlEvent::Device(device(2, &["old"])));
        assert_eq!(home.devices[&[2; 16]].tags, [tag("old")]);
        home.tell(ControlEvent::DeviceGone([2; 16]));
        home.tell(ControlEvent::DeviceGone([5; 16]));
        assert_eq!(owners(&home), [1]);

        // One was removed while the line was broken.
        home.tell(ControlEvent::Away);
        home.tell(ControlEvent::Active(true));
        home.tell(ControlEvent::Device(device(3, &[])));
        assert_eq!(owners(&home), [1, 3]);
        home.tell(ControlEvent::Complete);
        assert_eq!(owners(&home), [3]);
        // An older EvolOS has the devices now.
        home.tell(ControlEvent::Away);
        home.tell(ControlEvent::Active(true));
        home.measure("light", OFF);
        home.tell(ControlEvent::Complete);
        assert_eq!(owners(&home), [7]);
        // And then the first one is paired with a newer one.
        home.tell(ControlEvent::Device(device(4, &[])));
        assert_eq!(owners(&home), [4]);
    });
}

/// The old one is only gone once all are named, and the new one comes before that.
#[test]
fn a_new_device_finds_its_place_in_a_full_list() {
    let numbered = |number: usize| {
        let mut device = device(0, &["Room: Kitchen"]);
        device.owner[..2].copy_from_slice(&(number as u16).to_be_bytes());
        device
    };
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    for number in 0..MAX_DEVICES {
        home.tell(ControlEvent::Device(numbered(number)));
    }
    home.tell(ControlEvent::Complete);
    home.tell(ControlEvent::Away);
    home.tell(ControlEvent::Active(true));
    // The new one comes first, and an old one from the middle is gone.
    let gone = MAX_DEVICES / 2;
    let there = (0..=MAX_DEVICES).rev().filter(|number| *number != gone);
    for number in there.clone() {
        home.tell(ControlEvent::Device(numbered(number)));
    }
    home.tell(ControlEvent::Complete);
    let expected = there.map(numbered).map(|device| (device.owner, device));
    assert_eq!(home.devices, expected.collect());
}

#[test]
fn a_mad_device_management_names_only_so_many_devices() {
    let mut home = Home::with(&[]);
    for number in 0..MAX_DEVICES as u16 + 50 {
        let mut long = device(1, &[]);
        long.owner[..2].copy_from_slice(&number.to_be_bytes());
        long.name = "ä".repeat(MAX_NAME);
        long.tags = vec![
            Tag {
                group: None,
                value: "\u{7}".into()
            };
            100
        ];
        home.tell(ControlEvent::Device(long));
    }
    assert_eq!(home.devices.len(), MAX_DEVICES);
    let mut all = home.devices.values();
    assert!(all.all(|one| one.name.len() <= MAX_NAME && one.tags.is_empty()));
}
