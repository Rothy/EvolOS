//! The same clicks again and again, and each time something ends one message later.

use evolos_protocol::Updates;

use super::*;

/// One of everything that a person at a computer without the list can want.
fn click_all(people: &mut People, at: usize, turn: usize) {
    let (first, second) = (people.thing(0), people.thing(1));
    let requests = [
        people.switch(0, turn.is_multiple_of(2)),
        people.tag(first),
        people.tag(shelf(1)),
        DevicesRequest::Watch(Some(first)),
        people.say(second),
        people.read(1),
        people.folders(),
        people.set_wifi(),
        people.rename_unit(),
        people.introduce(),
        DevicesRequest::Allow {
            device: shelf(2),
            rights: Rights::ALL,
        },
        DevicesRequest::Updates {
            device: shelf(2),
            updates: Updates::Never,
        },
        people.rename(shelf(1)),
        people.switch(1, turn.is_multiple_of(2)),
        // Nobody has it.
        people.tag(shelf(900)),
        DevicesRequest::StopMoving,
    ];
    for request in requests {
        people.click(at, request);
    }
    people.rename_both(at, second);
    people.plug(at, shelf(100 + turn));
}

/// An introduction needs its place again.
fn clean(people: &mut People) {
    let keeper = people.keepers()[0];
    for info in people.all[keeper].screen.list.introductions.clone() {
        let introduction = info.introduction;
        let id = 0;
        let request = DevicesRequest::EndIntroduction { id, introduction };
        people.click(keeper, request);
    }
}

/// The chat ends and the next one is there at once, with the same numbers for other things.
/// Nothing that belongs to the last one gets to it.
#[test]
fn a_chat_ends_at_each_moment() {
    for who in [0, 1] {
        let mut people = People::new(2, 4);
        for count in 0..40 {
            people.home.wire = Wire::ByHand;
            click_all(&mut people, 1, count);
            if who == 0 {
                let request = people.switch(0, true);
                people.click(0, request);
            }
            for _ in 0..count {
                people.step(400);
            }
            people.end_chat(who);
            people.start_chat(who);
            for steps in [0, count % 5, 20] {
                for _ in 0..steps {
                    people.step(400);
                }
                for request in [
                    people.switch(1, count % 4 < 2),
                    people.read(0),
                    people.tag(shelf(2)),
                    people.set_wifi(),
                    DevicesRequest::Watch(Some(people.thing(0))),
                ] {
                    people.click(who, request);
                }
            }
            people.settle();
            assert!(people.all[0].screen.has(shelf(100 + count)), "{count}");
            clean(&mut people);
            people.pass(1);
        }
    }
}

/// `who` says so many messages before the line ends. In both directions, and also with
/// everything on its way in one piece, which is lost together.
#[test]
fn the_line_ends_at_each_message() {
    for wire in [Wire::Cut, Wire::Joined] {
        for who in [0, 1] {
            let mut people = People::new(2, 4);
            people.home.wire = wire;
            let mut count = 0;
            loop {
                people.home.breaks = Some((who, count));
                click_all(&mut people, 1, count);
                people.pass(2);
                let is_over = people.home.breaks.is_some();
                people.settle();
                for paired in 0..=count {
                    assert!(people.all[0].screen.has(shelf(100 + paired)));
                }
                if is_over {
                    break;
                }
                clean(&mut people);
                people.pass(1);
                count += 1;
            }
            assert!(count > 10, "{count}");
        }
    }
}

/// The next chat at the computer with the list has the same numbers, and an answer to the
/// last one is late.
#[test]
fn an_answer_for_a_chat_that_is_gone_goes_nowhere() {
    let mut people = People::new(2, 1);
    let request = people.introduce();
    people.click(0, request);
    people.end_chat(0);
    people.start_chat(0);
    // It has number 1 as well, and its own answer would be the second one.
    let request = people.read(1);
    people.click(0, request);
    people.pass(12);
    people.settle();
}

/// The next computer does not answer, so the list stays where it is. Nobody has to open
/// their page again.
#[test]
fn a_page_that_opens_while_the_list_should_move_gets_its_news() {
    let mut people = People::new(3, 1);
    people.home.stands = Some(2);
    let next = people.key(2);
    people.home.ask(0, DevicesRequest::ChangeActive(next));
    people.pass(1);
    let request = people.tag(shelf(0));
    people.click(0, request);
    assert_eq!(people.ended_same.len(), 1, "the list is changing hands");
    for at in [0, 1] {
        let page = people.thing(at);
        people.click(at, DevicesRequest::Watch(Some(page)));
    }
    // So long, the first one waits for the answer.
    people.pass(12);
    people.settle();
    assert_eq!(people.keepers(), [0]);
    let pages = people.all[..2].iter().map(|person| person.screen.page);
    assert!(pages.into_iter().all(|page| page.is_some()));
    assert!(people.all[..2].iter().all(|person| person.screen.news > 0));
}

/// It left the list and came back before the other computer could hear of it. There, the
/// page closes as it does here, because nobody asks the device for it any more.
#[test]
fn a_page_closes_when_its_device_was_paired_again() {
    let mut people = People::new(2, 1);
    let device = shelf(0);
    people.click(1, DevicesRequest::Watch(Some(device)));
    people.pass(1);
    people.click(0, DevicesRequest::Remove { device });
    people.plug(0, device);
    people.pass(1);
    assert!(people.all[1].screen.has(device));
    assert_eq!(people.all[1].screen.page, None);
    people.settle();
}
