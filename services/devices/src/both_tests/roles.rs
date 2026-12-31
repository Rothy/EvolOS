//! Another computer gets the list while people click.

use super::*;

const SHELVES: usize = 90;

/// How the list moves in the middle of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    /// The person at the first computer gives it to the third one.
    ToAnother,
    /// Or to the one where somebody clicks.
    ToTheClicks,
    /// The person who clicks wants it as well.
    Asked,
    /// The next one cannot save it, and says so only when it should have it.
    CannotSave,
    /// The line to the next one ends in between.
    LineEnds,
    /// The first computer loses its power, and somebody takes over.
    PowerCut,
}

impl People {
    /// Something that is no wish about the devices.
    fn order(&mut self, at: usize, request: DevicesRequest) {
        self.home.ask(at, request);
        self.look();
    }

    /// A hundred requests in one click, one for each device and some more.
    fn hundred_clicks(&mut self, at: usize, on: bool) -> Vec<(PublicKey, String)> {
        let mut marks = Vec::new();
        for number in 0..SHELVES {
            if number % 30 == 10 {
                let switch = self.switch(number / 30 % 2, on);
                self.click(at, switch);
            }
            if number % 20 == 5 {
                let read = self.read(number / 20 % 2);
                self.click(at, read);
            }
            let request = self.tag(shelf(number));
            marks.push((shelf(number), mark(&request).unwrap()));
            self.click(at, request);
        }
        let more = [self.set_wifi(), self.rename_unit(), self.folders()];
        more.into_iter().for_each(|one| self.click(at, one));
        marks
    }

    fn change(&mut self, change: Change) {
        let (kitchen, office) = (self.key(1), self.key(2));
        match change {
            Change::ToAnother => self.order(0, DevicesRequest::ChangeActive(office)),
            Change::ToTheClicks => self.order(0, DevicesRequest::ChangeActive(kitchen)),
            Change::Asked => self.order(1, DevicesRequest::ChangeActive(kitchen)),
            Change::CannotSave => {
                let fails = evolos_protocol::Saving::Fails;
                self.home.pcs[2].center.saved(fails);
                self.order(0, DevicesRequest::ChangeActive(office));
            }
            Change::LineEnds => {
                self.order(0, DevicesRequest::ChangeActive(office));
                self.home.breaks = Some((2, 1));
            }
            Change::PowerCut => {
                self.switch_pc(0, false);
                self.order(2, DevicesRequest::TakeOver);
            }
        }
    }
}

/// Each request is done once, or a person reads that it was not done, or that nobody knows.
#[test]
fn the_list_moves_in_the_middle_of_a_hundred_requests() {
    for change in [
        Change::ToAnother,
        Change::ToTheClicks,
        Change::Asked,
        Change::CannotSave,
        Change::LineEnds,
        Change::PowerCut,
    ] {
        let mut counts = Vec::new();
        let (mut has_done_some, mut keepers) = (false, BTreeSet::new());
        for (round, steps) in [0, 0, 1, 2, 3, 5, 8, 12, 18].into_iter().enumerate() {
            let mut people = People::new(3, SHELVES);
            people.home.wire = Wire::ByHand;
            let marks = people.hundred_clicks(1, round % 2 == 0);
            for _ in 0..steps {
                people.step(1500);
            }
            if round % 2 == 1 {
                // The next requests are on their way in front of the change.
                people.home.wake(1);
            }
            people.change(change);
            if round % 2 == 1 {
                // They come in small pieces before anybody goes on with something else.
                for _ in 0..30 {
                    for (to, line) in people.home.arriving() {
                        people.home.deliver(to, line, 100);
                    }
                }
            }
            for _ in 0..20 {
                people.step(1500);
            }
            people.home.wire = [Wire::Cut, Wire::Joined][round % 2];
            people.pass(6);
            // Clicks in this moment are not lost either.
            let late = people.tag(shelf(3));
            people.click(1, late);
            people.settle();

            let keeper = people.keepers()[0];
            keepers.insert(keeper);
            let done = marks.iter().filter(|(_, mark)| people.was.contains(mark));
            let done: Vec<_> = done.collect();
            counts.push(done.len());
            has_done_some |= (1..SHELVES).contains(&done.len());
            if change != Change::PowerCut {
                // What was done goes along with the list.
                for (device, mark) in done.iter().filter(|(device, _)| *device != shelf(3)) {
                    let shown = &people.all[keeper].screen.list.devices[&device.0];
                    assert_eq!(shown.info.tags[0].value, *mark, "{change:?} {steps}");
                }
            }
        }
        assert!(
            has_done_some,
            "{change:?} was never in the middle: {counts:?}"
        );
        let expected = match change {
            Change::ToAnother | Change::PowerCut => 2,
            Change::ToTheClicks | Change::Asked => 1,
            Change::CannotSave | Change::LineEnds => 0,
        };
        assert!(keepers.contains(&expected), "{change:?}: {keepers:?}");
    }
}

/// Each message of a change gets lost once, while somebody clicks.
#[test]
fn a_change_loses_each_message_once() {
    for wire in [Wire::Cut, Wire::Joined] {
        for who in 0..3 {
            let mut people = People::new(3, 4);
            people.home.wire = wire;
            for count in 0..14 {
                let keeper = people.keepers()[0];
                let next = people.key((keeper + 1) % 3);
                let clicker = (keeper + 1 + count % 2) % 3;
                people.home.breaks = Some(((keeper + who) % 3, count));
                for request in [
                    people.switch(0, count % 4 < 2),
                    people.tag(shelf(0)),
                    people.folders(),
                ] {
                    people.click(clicker, request);
                }
                people.order(keeper, DevicesRequest::ChangeActive(next));
                let request = people.tag(shelf(1));
                people.click(clicker, request);
                people.pass(1);
                let request = people.switch(1, count % 4 < 2);
                people.click(clicker, request);
                people.settle();
            }
        }
    }
}

/// Two that keep the list at the same time find out who is right. Everybody clicks.
#[test]
fn whoever_was_overruled_shows_what_the_other_one_has() {
    for back in [1, 20, 70] {
        let mut people = People::new(3, 6);
        people.home.split();
        people.look();
        let request = people.tag(shelf(0));
        people.click(1, request);
        people.pass(back);
        people.order(1, DevicesRequest::TakeOver);
        assert_eq!(people.keepers(), [0, 1]);
        for at in [0, 1] {
            let request = people.tag(shelf(at + 1));
            people.click(at, request);
            let request = people.rename(shelf(4));
            people.click(at, request);
        }
        people.pass(1);
        assert_eq!(people.state(1), DeskState::Here);
        people.home.is_split = false;
        for _ in 0..10 {
            people.pass(3);
            for at in 0..3 {
                let request = people.tag(shelf(at));
                people.click(at, request);
                let request = people.switch(0, at == 1);
                people.click(at, request);
            }
        }
        people.settle();
        assert_eq!(people.keepers(), [1]);
    }
}
