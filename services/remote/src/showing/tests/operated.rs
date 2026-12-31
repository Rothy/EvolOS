//! What the person far away does, on its way to the display, and the answers.

use super::*;
use evolos_protocol::{Hand, Hands, Key, Missed, keys};
use evolos_remote_sdk::{Heard, Talk};

/// A computer that says what it likes, and the session with it.
struct Other {
    showing: Showing,
    talk: Talk<ToShown, ToLooker>,
    copy: Vec<u32>,
    now: Duration,
}

impl Other {
    /// Picture 1 has left, and the screen has been calm since then.
    fn new(what: What) -> Other {
        let mut showing = Showing::new(random);
        showing.request(start_to(what, 7, 1), at(0));
        showing.show(screen(), at(0));
        let (talk, first) = Talk::look(&RemoteSecret([7; 32]), random).unwrap();
        showing.arrived(&first, at(0));
        let mut other = Other {
            showing,
            talk,
            copy: vec![0x12_3456; WIDTH * HEIGHT],
            now: at(0),
        };
        other.draw(1);
        assert!(other.heard().contains(&ToLooker::Picture {
            number: 1,
            scene: scene(1)
        }));
        other.now = at(5000);
        other
    }

    fn draw(&mut self, number: u64) {
        let (area, scene) = (whole(), scene(number));
        self.showing
            .show(ShowEvent::Drawn { area, scene }, self.now);
    }

    fn say(&mut self, message: &ToShown) {
        let bytes = self.talk.write(message).unwrap();
        self.showing.arrived(&bytes, self.now);
    }

    fn hand(&mut self, count: u32, picture: u32, hand: Hand) {
        self.say(&ToShown::Hand {
            count,
            picture,
            hand,
        });
    }

    /// What it hears.
    fn heard(&mut self) -> Vec<ToLooker> {
        let mut all = Vec::new();
        loop {
            let copy = &self.copy;
            let read = |start: usize, line: &mut [u32]| {
                line.copy_from_slice(&copy[start..][..line.len()]);
            };
            match self.showing.next(self.now, read) {
                Next::Bytes(bytes) => self.talk.arrived(&bytes),
                Next::Again => {}
                Next::Nothing => return all,
            }
            while let Some(heard) = self.talk.hear().unwrap() {
                if let Heard::Message(message) = heard {
                    all.push(message);
                }
            }
        }
    }

    /// What the display gets.
    fn requests(&mut self) -> Vec<ShowRequest> {
        let copy = &self.copy;
        let read = |start: usize, line: &mut [u32]| {
            line.copy_from_slice(&copy[start..][..line.len()]);
        };
        core::iter::from_fn(|| self.showing.next_request(self.now, read)).collect()
    }
}

fn scene(number: u64) -> Scene {
    let asks = false;
    Scene { number, asks }
}

fn pointer(x: u32, y: u32, pressed: bool) -> Hand {
    Hand::Pointer { x, y, pressed }
}

fn request(count: u32, scene: u64, moved: bool, hand: Hand) -> ShowRequest {
    ShowRequest::Hand {
        count,
        scene,
        moved,
        hand,
    }
}

#[test]
fn a_picture_becomes_its_scene_and_nothing_else_changes() {
    let mut other = Other::new(What::Operate);
    other.draw(2);
    other.heard();
    let key = Hand::Key(Key {
        usage: keys::ENTER,
        shift: true,
        ..Key::default()
    });
    // Places are for the display to look at.
    let far = pointer(u32::MAX, u32::MAX, true);
    let all = [(1, 1, key), (2, 0, Hand::Wheel(-3)), (3, 2, far)];
    for (count, picture, hand) in all {
        other.hand(count, picture, hand);
    }
    let expected = [
        request(1, 1, false, key),
        request(2, 0, false, Hand::Wheel(-3)),
        request(3, 2, false, far),
    ];
    assert_eq!(other.requests(), expected);
    assert_eq!(other.requests(), []);
}

#[test]
fn whoever_only_looks_cannot_do_anything() {
    let mut other = Other::new(What::See);
    // Not even with a picture that there never was.
    other.hand(1, 99, pointer(5, 5, true));
    assert_eq!(other.requests(), []);
    let missed = Some(Missed::Click);
    other
        .showing
        .show(ShowEvent::Took { count: 1, missed }, other.now);
    other.showing.show(ShowEvent::HandHere(true), other.now);
    assert_eq!(other.heard(), [ToLooker::Alive]);
    assert_eq!(
        other.showing.next_event(false, other.now),
        Some(SessionEvent::Works)
    );
    assert_eq!(other.showing.next_event(false, other.now), None);
}

#[test]
fn nobody_clicks_on_a_picture_that_never_left() {
    let mut other = Other::new(What::Operate);
    other.hand(1, 2, pointer(5, 5, true));
    assert_eq!(other.requests(), []);
    assert_eq!(other.heard(), [ToLooker::Bye(RemoteEnd::Fault)]);
}

#[test]
fn what_moves_below_the_pointer_is_said_with_the_press_only() {
    let mut other = Other::new(What::Operate);
    other.hand(1, 1, pointer(70, 70, false));
    other.requests();
    other.now += at(1000);
    other.copy.fill(0x65_4321);
    other.draw(1);
    // It is on the screen, and has not left yet.
    assert_eq!(other.requests(), []);
    other.now += at(50);
    let press = pointer(70, 70, true);
    other.hand(2, 1, press);
    other.hand(3, 1, press);
    other.hand(4, 1, Hand::LetGo);
    other.hand(5, 1, press);
    other.hand(6, 1, pointer(70, 70, false));
    other.hand(7, 1, press);
    let expected = [
        request(2, 1, true, press),
        request(3, 1, false, press),
        request(4, 1, false, Hand::LetGo),
        request(5, 1, false, press),
        request(6, 1, false, pointer(70, 70, false)),
        request(7, 1, true, press),
    ];
    assert_eq!(other.requests(), expected);
    // Whoever has seen it means it.
    other.heard();
    other.hand(8, 2, pointer(70, 70, false));
    other.hand(9, 2, press);
    let last = other.requests().pop();
    assert_eq!(last, Some(request(9, 1, false, press)));
}

/// On a slow line, the answers wait for no tile, and a reason comes right before its number.
#[test]
fn answers_go_before_the_picture() {
    let mut other = Other::new(What::Operate);
    let mut dice = 7_u32;
    for point in &mut other.copy {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *point = dice >> 8;
    }
    other.draw(2);
    // Nobody confirms anything, so at some time there is no room for tiles any more.
    other.heard();
    let took = |count, missed| ShowEvent::Took { count, missed };
    // What was refused after the click was for what it would have done.
    let all = [
        (1, None),
        (2, Some(Missed::Click)),
        (3, Some(Missed::Key)),
        (4, None),
    ];
    for (count, missed) in all {
        other.showing.show(took(count, missed), other.now);
    }
    other.showing.show(ShowEvent::HandHere(true), other.now);
    let expected = [
        ToLooker::HandThere(true),
        ToLooker::Missed(Missed::Click),
        ToLooker::Took(4),
    ];
    assert_eq!(other.heard(), expected);
    // Only what is new.
    other.showing.show(ShowEvent::HandHere(false), other.now);
    other.showing.show(ShowEvent::HandHere(true), other.now);
    other.showing.show(took(5, None), other.now);
    assert_eq!(other.heard(), [ToLooker::Took(5)]);
}

#[test]
fn the_end_takes_with_it_what_the_display_has_not_got() {
    let mut other = Other::new(What::Operate);
    other.hand(1, 1, pointer(5, 5, true));
    other.showing.line_is_gone(other.now);
    assert_eq!(other.requests(), []);
}

#[test]
fn the_view_and_this_cell_understand_each_other() {
    let mut world = World::with(What::Operate);
    world.tell(whole());
    world.calm_down();
    world.now += at(1000);
    let pressed = true;
    world.looking.take(
        ToView::Pointer {
            x: 9,
            y: 8,
            pressed,
        },
        world.now,
    );
    world.calm_down();
    let copy = world.copy.clone();
    let read = |start: usize, line: &mut [u32]| {
        line.copy_from_slice(&copy[start..][..line.len()]);
    };
    let first = world.showing.next_request(world.now, read);
    assert_eq!(first, Some(request(1, 1, false, pointer(9, 8, true))));
    let missed = Some(Missed::Click);
    world
        .showing
        .show(ShowEvent::Took { count: 1, missed }, world.now);
    world.show(9);
    for bytes in world.to_looker.drain(..) {
        world.looking.arrived(&bytes, world.now);
    }
    world.looking.draw(&mut world.window, world.now);
    let said: Vec<_> = core::iter::from_fn(|| world.looking.viewer.next_message()).collect();
    assert!(
        said.contains(&FromView::Hands(Hands::MissedClick)),
        "{said:?}"
    );
}
