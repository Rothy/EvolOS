//! Lines and chats that stand still, and lists that are long.

use evolos_protocol::MAX_DEVICES;

use crate::tests::output;

use super::*;

/// The line stays, and the other direction works.
#[test]
fn one_direction_stands_still() {
    // From the computer without the list, and from the one with it.
    for (who, wire) in [
        (1, Wire::Cut),
        (0, Wire::Cut),
        (1, Wire::Joined),
        (0, Wire::Joined),
    ] {
        let mut people = People::new(2, 20);
        people.home.wire = wire;
        people.all[1].screen.states.clear();
        people.home.stands = Some(who);
        let mut requests = vec![people.switch(0, true), people.read(1), people.set_wifi()];
        requests.extend((0..15).map(|at| people.tag(shelf(at))));
        requests
            .into_iter()
            .for_each(|request| people.click(1, request));
        let own = people.tag(shelf(17));
        let mark = mark(&own).unwrap();
        people.click(0, own);
        people.pass(12);
        let shown = &people.all[1].screen.list.devices[&shelf(17).0];
        let sees_it = shown.info.tags.iter().any(|tag| tag.value == mark);
        assert_eq!(sees_it, who == 1, "the other direction works");
        assert!(!people.is_quiet(), "nobody says that something is done");
        // Only nobody knows it here.
        assert_eq!(people.home.things[0].0.did.is_empty(), who == 1);
        people.home.stands = None;
        people.pass(1);
        let open = people.all[1].clicks.values();
        let open: Vec<_> = open.filter(|one| one.fate == Fate::Open).collect();
        assert!(
            people.is_quiet(),
            "{who} {wire:?} {:?} {}",
            people.state(1),
            open.len()
        );
        let clicks = people.all[1].clicks.values();
        assert!(clicks.into_iter().all(|click| click.fate == Fate::Done));
        people.settle();
        assert_eq!(people.all[1].screen.states, [], "the page stays as it is");

        // Longer than that, and the line ends.
        people.home.stands = Some(who);
        let request = people.switch(0, false);
        people.click(1, request);
        people.pass(40);
        let clicks: Vec<Fate> = people.all[1].clicks.values().map(|one| one.fate).collect();
        assert_eq!(clicks, [Fate::Unknown]);
        people.settle();
    }
}

/// Its chat hangs, and everybody else goes on as before.
#[test]
fn a_manager_that_reads_nothing_holds_up_nobody() {
    let mut people = People::new(3, 40);
    people.home.pcs[2].reads = false;
    let mut most = 0;
    for second in 0..60 {
        for at in [0, 1] {
            let requests = [
                people.switch(at, second % 2 == 0),
                people.tag(shelf(second % 40)),
                people.rename(shelf((second + 7) % 40)),
                people.folders(),
            ];
            requests
                .into_iter()
                .for_each(|request| people.click(at, request));
        }
        people.pass(1);
        assert!(people.is_quiet(), "{second}");
        let clicks = people.all[1].clicks.values();
        assert!(clicks.into_iter().all(|click| click.fate == Fate::Done));
        most = most.max(people.home.pcs[0].center.desk.kept());
    }
    // One mark for each device and each edit of the other two, and what is on its way.
    assert!(most <= 2 * (42 + 1) + 16 + 40, "{most}");
    people.settle();
}

/// Two people put another tag on every device of a long list in the same moment, and a third
/// one gives names.
#[test]
fn three_people_change_five_hundred_devices() {
    for breaks in [None, Some((1, 150)), Some((0, 150))] {
        let mut people = People::new(3, MAX_DEVICES - THINGS);
        people.home.wire = Wire::Joined;
        for at in 0..MAX_DEVICES - THINGS {
            let who = [1, 2, 0][at % 3];
            for who in [who, (who + 1) % 3] {
                let request = match who {
                    0 => people.rename(shelf(at)),
                    _ => people.tag(shelf(at)),
                };
                people.click(who, request);
            }
        }
        people.home.breaks = breaks;
        people.pass(2);
        assert!(people.is_quiet() || breaks.is_some());
        people.settle();
    }
}

/// The list needs many messages, and the page of the third computer never says that nobody
/// answers.
#[test]
fn a_long_list_moves_without_a_word_on_other_pages() {
    for wire in [Wire::Cut, Wire::Joined] {
        let mut home = Home::with_pcs_and_things(3, THINGS, true);
        for at in 0..MAX_DEVICES - THINGS {
            let devices = &mut home.pcs[0].center.devices;
            devices.add(shelf(at), &format!("Shelf {at}"), &[]).unwrap();
            let functions = [output("light", 8), output("heater", 9)];
            devices.know(shelf(at), &functions, "in the attic");
        }
        let size = home.pcs[0].center.devices.save().len();
        assert!(size > 45 * 1024, "{size}");
        let mut people = People::with(home, 3, 0);
        people.home.wire = wire;
        for next in [2, 1, 0] {
            let keeper = people.keepers()[0];
            let other = 3 - keeper - next;
            for person in &mut people.all {
                person.screen.states.clear();
            }
            let key = people.key(next);
            people.home.ask(keeper, DevicesRequest::ChangeActive(key));
            people.pass(9);
            assert!(people.is_quiet(), "{:?}", people.all[other].screen.states);
            let states = |at: usize| people.all[at].screen.states.clone();
            let [asking, open] = [DeskState::Asking, DeskState::Open];
            assert_eq!(states(other), [asking, open]);
            assert_eq!(states(keeper), [asking, open]);
            assert_eq!(states(next), [DeskState::Here]);
            people.settle();
        }
    }
}
