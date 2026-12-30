//! The person uses mouse and keyboard at the other computer.

use super::*;
use evolos_protocol::{Hand, Hands, Key, Missed, keys};

impl Test {
    /// The person has had picture 1 in front for a second.
    fn operated() -> Test {
        let mut test = Test::with(What::Operate);
        test.say(screen());
        test.picture(1, 0x11);
        test.draw();
        test.heard();
        test.now = at(1000);
        test
    }

    fn take(&mut self, event: ToView) {
        self.looking.take(event, self.now);
    }

    fn point(&mut self, x: i32, y: i32, pressed: bool) {
        self.take(ToView::Pointer { x, y, pressed });
    }

    fn press(&mut self, usage: u8) {
        let key = Key {
            usage,
            ..Key::default()
        };
        self.take(ToView::Key { key, letter: None });
    }

    fn hands(&mut self) -> Vec<Hand> {
        let all = self
            .heard()
            .into_iter()
            .filter_map(|message| match message {
                ToShown::Hand { hand, .. } => Some(hand),
                _ => None,
            });
        all.collect()
    }

    fn news(&mut self) -> Vec<Hands> {
        self.looking.draw(&mut self.memory, self.now);
        let messages = core::iter::from_fn(|| self.looking.viewer.next_message());
        let all = messages.filter_map(|message| match message {
            FromView::Hands(hands) => Some(hands),
            _ => None,
        });
        all.collect()
    }
}

fn pointer(x: u32, y: u32, pressed: bool) -> Hand {
    Hand::Pointer { x, y, pressed }
}

#[test]
fn a_click_leaves_with_the_picture_that_was_seen() {
    let mut test = Test::operated();
    test.point(20, 30, true);
    test.point(20, 30, false);
    test.press(keys::TAB);
    let hand = |count, hand| ToShown::Hand {
        count,
        picture: 1,
        hand,
    };
    let key = Key {
        usage: keys::TAB,
        ..Key::default()
    };
    let expected = [
        hand(1, pointer(20, 30, true)),
        hand(2, pointer(20, 30, false)),
        hand(3, Hand::Key(key)),
    ];
    assert_eq!(test.heard(), expected);
    // The next picture is there for a moment only, so a click still means the last one.
    test.picture(2, 0x22);
    test.draw();
    test.now += at(99);
    test.point(20, 30, true);
    let clicked = hand(4, pointer(20, 30, true));
    assert_eq!(test.heard(), [ToShown::Shown(2), clicked]);
}

#[test]
fn whoever_only_looks_says_nothing_and_hears_nothing() {
    let mut test = Test::new();
    test.say(screen());
    test.picture(1, 0x11);
    test.draw();
    test.heard();
    test.point(20, 30, true);
    test.take(ToView::Wheel(1));
    test.press(keys::ENTER);
    test.take(ToView::Leave);
    test.say(ToLooker::HandThere(true));
    test.say(ToLooker::Missed(Missed::Click));
    test.say(ToLooker::Took(7));
    test.now = at(1500);
    assert_eq!(test.news(), []);
    assert_eq!(test.heard(), []);
    assert_eq!(test.event(), None);
}

#[test]
fn nothing_leaves_for_a_view_that_nobody_sees_or_that_is_over() {
    let mut test = Test::operated();
    test.point(20, 30, true);
    test.heard();
    test.take(ToView::Visible(false));
    test.press(keys::A);
    test.take(ToView::Wheel(1));
    assert_eq!(test.hands(), [Hand::LetGo]);
    // The button goes up somewhere else. The other side hears of it as well.
    test.point(-1, -1, false);
    assert_eq!(test.hands(), [pointer(20, 30, false)]);
    test.point(20, 30, true);
    test.take(ToView::Visible(true));
    test.draw();
    test.point(20, 30, true);
    test.point(20, 30, false);
    assert_eq!(test.hands(), [], "that press was for something else");

    test.say(ToLooker::Bye(RemoteEnd::StoppedThere));
    test.point(20, 30, true);
    test.press(keys::A);
    test.now += at(5000);
    assert_eq!(test.news(), []);
    assert_eq!(test.heard(), []);
}

#[test]
fn a_card_of_this_computer_takes_the_click_and_the_picture_with_it() {
    let mut test = Test::operated();
    test.point(20, 30, true);
    test.heard();
    // The chat says it in this order.
    test.take(ToView::Leave);
    test.point(-1, -1, false);
    test.take(ToView::Visible(false));
    assert_eq!(test.hands(), [Hand::LetGo, pointer(20, 30, false)]);
    test.take(ToView::Visible(true));
    test.draw();
    test.say(ToLooker::Took(3));
    test.point(20, 30, true);
    let heard = test.heard();
    let is_unseen = matches!(heard[..], [ToShown::Hand { picture: 0, .. }]);
    assert!(is_unseen, "nobody has seen it for long enough: {heard:?}");
}

/// A card of this computer took the Tab. So letters would go into the field before it.
#[test]
fn after_a_card_of_this_computer_letters_need_a_click() {
    for has_begun in [false, true] {
        let mut test = Test::operated();
        if has_begun {
            test.press(keys::A);
            assert_eq!(test.hands().len(), 1);
            test.say(ToLooker::Took(1));
        }
        test.take(ToView::Visible(false));
        test.now += at(5000);
        test.news();
        test.take(ToView::Visible(true));
        let expected: &[Hands] = if has_begun { &[Hands::MissedPart] } else { &[] };
        assert_eq!(test.news(), expected);
        // The Tab is for the field after the one of the first Tab.
        if has_begun {
            test.press(keys::TAB);
        }
        test.press(keys::A);
        assert_eq!(test.hands().len(), usize::from(!has_begun));
        if has_begun {
            test.point(20, 30, true);
            test.point(20, 30, false);
            assert_eq!(test.hands().len(), 2);
            test.say(ToLooker::Took(3));
            assert_eq!(test.news(), [Hands::Fine]);
            test.press(keys::A);
            assert_eq!(test.hands().len(), 1);
        }
    }
}

#[test]
fn the_person_hears_how_it_goes() {
    let mut test = Test::operated();
    test.point(20, 30, true);
    test.point(20, 30, false);
    test.heard();
    assert_eq!(test.looking.rest(test.now), Some(at(1000)));
    test.now += at(1000);
    assert_eq!(test.news(), [Hands::Slow]);
    test.say(ToLooker::Missed(Missed::Click));
    test.say(ToLooker::Took(1));
    test.say(ToLooker::Took(2));
    // The answer was only late, so the connection is not the reason.
    assert_eq!(test.news(), [Hands::Fine, Hands::MissedClick]);
    test.say(ToLooker::HandThere(true));
    assert_eq!(test.news(), [Hands::HandThere]);
    test.say(ToLooker::HandThere(false));
    assert_eq!(test.news(), [Hands::MissedClick], "it is still missing");
    test.press(keys::ENTER);
    assert_eq!(test.hands(), [], "nobody has read that yet");
    test.now += at(1000);
    test.press(keys::ENTER);
    assert_eq!(test.hands().len(), 1);
    test.say(ToLooker::Took(3));
    assert_eq!(test.news(), [Hands::Fine]);
    // An answer to something that never left.
    test.say(ToLooker::Took(4));
    assert_eq!(test.heard(), [ToShown::Bye(RemoteEnd::Fault)]);
    assert_eq!(test.event(), ended(RemoteEnd::Fault));
}

/// Letters that waited leave together, and nothing else happens after that.
#[test]
fn it_says_that_all_is_fine_as_soon_as_the_letters_have_left() {
    let mut test = Test::operated();
    test.press(keys::A);
    test.heard();
    test.now += at(1000);
    test.press(keys::A);
    assert_eq!(test.news(), [Hands::Slow]);
    test.now += at(5000);
    test.say(ToLooker::Took(1));
    assert_eq!(test.hands().len(), 1);
    let messages = core::iter::from_fn(|| test.looking.viewer.next_message());
    let fine = FromView::Hands(Hands::Fine);
    assert_eq!(messages.collect::<Vec<_>>(), [fine]);
}

/// The place belongs to what the person sees, and not to the part that comes next.
#[test]
fn in_real_size_a_click_is_for_the_point_below_the_pointer() {
    let mut test = Test::operated();
    let (width, height) = (60, 50);
    test.take(ToView::Size { width, height });
    test.point(0, 0, false);
    test.take(ToView::RealSize(true));
    test.memory = vec![0; 60 * 50];
    test.draw();
    test.heard();
    test.say(ToLooker::Took(1));
    // At the right edge of the window comes the right edge of the screen, 40 points
    // further. It is not drawn yet.
    test.point(59, 10, true);
    assert_eq!(test.hands(), [pointer(59, 10, true)]);
    test.looking.draw(&mut test.memory, test.now);
    test.take(ToView::Shown);
    test.say(ToLooker::Took(2));
    assert_eq!(test.hands(), [pointer(99, 10, true)], "now it is there");
    test.point(59, 10, false);
    assert_eq!(test.hands(), [pointer(99, 10, false)]);
}

#[test]
fn the_pointer_of_the_other_computer_is_not_drawn_twice() {
    let mut test = Test::operated();
    let has_pointer = |test: &mut Test| {
        test.draw();
        test.memory.iter().any(|point| *point != 0x11_1111)
    };
    test.say(ToLooker::Pointer { x: 50, y: 20 });
    assert!(has_pointer(&mut test), "the mouse here is elsewhere");
    test.point(20, 30, false);
    assert!(!has_pointer(&mut test));
    test.say(ToLooker::Pointer { x: 20, y: 30 });
    assert!(!has_pointer(&mut test));
    // Somebody there moves it. The person here wants to see where.
    test.say(ToLooker::HandThere(true));
    test.say(ToLooker::Pointer { x: 70, y: 20 });
    assert!(has_pointer(&mut test));
    test.say(ToLooker::HandThere(false));
    assert!(!has_pointer(&mut test));
    test.point(-1, -1, false);
    assert!(has_pointer(&mut test));
}

/// Otherwise the part and the pointer would chase each other.
#[test]
fn in_real_size_the_part_does_not_follow_the_echo_of_the_own_pointer() {
    let mut test = Test::operated();
    let (width, height) = (60, 50);
    test.take(ToView::Size { width, height });
    test.take(ToView::RealSize(true));
    test.memory = vec![0; 60 * 50];
    test.draw();
    test.point(20, 30, false);
    test.draw();
    let mut hands = test.hands();
    for x in [90, 5, 99, 0] {
        test.say(ToLooker::Pointer { x, y: 0 });
        assert!(!test.draw(), "nothing moves");
        test.say(ToLooker::Took(hands.len() as u32));
        hands.extend(test.hands());
    }
    assert_eq!(hands, [pointer(33, 30, false)]);
}
