use super::*;
use std::vec::Vec;

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn key(usage: u8) -> Key {
    Key {
        usage,
        ..Key::default()
    }
}

fn scene(number: u64, asks: bool) -> Scene {
    Scene { number, asks }
}

fn pointer(x: u32, y: u32, pressed: bool) -> Hand {
    Hand::Pointer { x, y, pressed }
}

/// The person has looked at picture 1 for a while.
fn operating() -> Operating {
    let mut operating = Operating::default();
    operating.in_front(Some((1, scene(10, false))), at(0));
    operating
}

/// The mouse is at this place of the picture.
fn point(operating: &mut Operating, place: Place, pressed: bool, now: Duration) {
    operating.point(Some(place), true, pressed, now);
}

fn leaving(operating: &mut Operating, now: Duration) -> Vec<Leaving> {
    core::iter::from_fn(|| operating.next(now)).collect()
}

fn hands(operating: &mut Operating, now: Duration) -> Vec<Hand> {
    let all = leaving(operating, now).into_iter();
    all.map(|(_, _, hand)| hand).collect()
}

#[test]
fn everything_leaves_in_its_order_and_with_its_number() {
    let mut test = operating();
    point(&mut test, (5, 5), false, at(500));
    assert_eq!(leaving(&mut test, at(500)), [(1, 1, pointer(5, 5, false))]);
    // More movements wait for the answer, and only the newest one counts.
    for x in 6..20 {
        point(&mut test, (x, 5), false, at(510));
    }
    assert_eq!(leaving(&mut test, at(510)), []);
    // Whatever happens at that place comes after it.
    test.wheel(3, at(520));
    test.wheel(i32::MAX, at(520));
    test.key(key(keys::ENTER), at(520));
    point(&mut test, (20, 5), true, at(530));
    point(&mut test, (21, 5), true, at(540));
    point(&mut test, (22, 5), false, at(550));
    let expected = [
        pointer(19, 5, false),
        Hand::Wheel(i32::MAX),
        Hand::Key(key(keys::ENTER)),
        pointer(20, 5, true),
        pointer(21, 5, true),
        pointer(22, 5, false),
    ];
    let all = leaving(&mut test, at(550));
    assert!(all.iter().map(|it| it.2).eq(expected), "{all:?}");
    assert!(all.iter().map(|it| it.0).eq(2..8));
    // The next movement leaves with the answer.
    point(&mut test, (30, 5), false, at(560));
    test.took(6).unwrap();
    assert_eq!(leaving(&mut test, at(560)), []);
    test.took(7).unwrap();
    assert_eq!(hands(&mut test, at(560)), [pointer(30, 5, false)]);
    // The same place again is nothing new.
    test.took(8).unwrap();
    point(&mut test, (30, 5), false, at(570));
    assert_eq!(leaving(&mut test, at(570)), []);
}

#[test]
fn a_click_is_for_the_picture_that_the_person_can_mean() {
    let mut test = Operating::default();
    let cited = |test: &mut Operating, now: Duration| {
        test.wheel(1, now);
        let all = leaving(test, now);
        test.took(test.count).unwrap();
        all[0].1
    };
    assert_eq!(cited(&mut test, at(0)), 0, "there is none");
    test.in_front(Some((1, scene(10, false))), at(1000));
    assert_eq!(cited(&mut test, at(1099)), 0);
    assert_eq!(cited(&mut test, at(1100)), 1);
    // A video. The newest one that is old enough counts, also if others came since.
    for number in 2..100 {
        let now = at(2000 + 40 * u64::from(number));
        test.in_front(Some((number, scene(10, false))), now);
        let expected = if number < 5 { 1 } else { number - 3 };
        if number >= 5 {
            assert_eq!(cited(&mut test, now), expected);
        }
    }
    assert!(test.fronts.len() < 6, "{}", test.fronts.len());
    // A card comes by itself. Its next pictures do not begin it anew.
    let begins = at(10_000);
    test.in_front(Some((100, scene(11, true))), begins);
    for number in 101..110 {
        let now = begins + at(50 * u64::from(number - 100));
        assert_eq!(cited(&mut test, now), 99);
        test.in_front(Some((number, scene(11, true))), now);
    }
    assert_eq!(cited(&mut test, begins + at(499)), 99);
    assert_eq!(cited(&mut test, begins + at(500)), 108);
    assert_eq!(cited(&mut test, begins + at(550)), 109);
    // A card of this computer was above it, so the person has to look anew.
    test.in_front(None, at(20_000));
    assert_eq!(cited(&mut test, at(21_000)), 0);
    test.in_front(Some((109, scene(11, true))), at(21_000));
    assert_eq!(cited(&mut test, at(21_499)), 0);
    assert_eq!(cited(&mut test, at(21_500)), 109);
}

#[test]
fn a_click_counts_for_the_picture_at_its_own_time() {
    let mut test = operating();
    point(&mut test, (5, 5), true, at(500));
    // The connection takes nothing for a moment, and another picture comes.
    test.in_front(Some((2, scene(11, false))), at(510));
    let all = leaving(&mut test, at(700));
    assert_eq!(all, [(1, 1, pointer(5, 5, true))]);
}

#[test]
fn a_held_button_says_so_each_half_second() {
    let mut test = operating();
    point(&mut test, (5, 5), true, at(1000));
    assert_eq!(hands(&mut test, at(1000)), [pointer(5, 5, true)]);
    for round in 1..10 {
        let now = 1000 + round * 500;
        assert_eq!(leaving(&mut test, at(now - 1)), []);
        assert_eq!(test.held_rest(at(now - 1)), Some(at(1)));
        // Also without an answer to anything, and to the newest place.
        if round == 5 {
            point(&mut test, (9, 5), true, at(now - 1));
        }
        let x = if round < 5 { 5 } else { 9 };
        assert_eq!(hands(&mut test, at(now)), [pointer(x, 5, true)], "{round}");
    }
    point(&mut test, (9, 5), false, at(9000));
    assert_eq!(hands(&mut test, at(9000)), [pointer(9, 5, false)]);
    assert_eq!(leaving(&mut test, at(60_000)), []);
    assert_eq!(test.rest(at(60_000)), None);
}

/// Ten impatient clicks never arrive later, and neither do the letters after them. Those
/// before them do, once and in their order.
#[test]
fn a_slow_connection_collects_no_clicks() {
    let mut test = operating();
    test.key(key(keys::A), at(1000));
    assert_eq!(leaving(&mut test, at(1000)).len(), 1);
    assert_eq!(test.rest(at(1000)), Some(at(1000)));
    assert_eq!(test.news(at(1999)), None);
    assert_eq!(test.news(at(2000)), Some(Hands::Slow));
    let mut typed = Vec::new();
    for number in 0..10 {
        let usages = [keys::A + number, keys::SPACE, keys::SPACE];
        for usage in usages {
            test.key(key(usage), at(2000));
            typed.push(Hand::Key(key(usage)));
        }
        assert_eq!(leaving(&mut test, at(2000)), []);
    }
    for round in 0..10 {
        let now = at(2000 + 10 * round);
        point(&mut test, (5, 5), true, now);
        point(&mut test, (6, 5), true, now);
        point(&mut test, (6, 5), false, now);
        test.key(key(keys::ENTER), now);
        test.wheel(1, now);
        for usage in [keys::A + round as u8, keys::SPACE, keys::SPACE] {
            test.key(key(usage), now);
        }
        assert_eq!(leaving(&mut test, now), []);
    }
    // A space after a click would press something.
    point(&mut test, (5, 5), true, at(2100));
    point(&mut test, (5, 5), false, at(2100));
    test.key(key(keys::SPACE), at(2100));
    assert_eq!(test.news(at(2100)), None, "it has said so");
    test.took(1).unwrap();
    assert_eq!(all_hands(&mut test, at(9000)), typed);
    // The space was for whatever the click would have chosen, so that is what is missing.
    assert_eq!(test.news(at(9000)), Some(Hands::MissedClick));
}

/// Nothing has an answer for more than a second.
fn slow() -> Operating {
    let mut test = operating();
    test.wheel(1, at(1000));
    leaving(&mut test, at(1000));
    test
}

/// It would press the button that has the focus there, long after the person wanted it.
#[test]
fn a_space_waits_only_after_what_really_writes() {
    let after = |keys: &[Key]| {
        let mut test = slow();
        for key in keys {
            test.key(*key, at(2000));
        }
        test.key(key(keys::SPACE), at(2000));
        test.took(1).unwrap();
        let space = Hand::Key(key(keys::SPACE));
        hands(&mut test, at(2000)).contains(&space)
    };
    const F5: u8 = 0x3E;
    let letter = key(keys::A);
    for usage in [
        keys::PAGE_UP,
        keys::PAGE_DOWN,
        keys::HOME,
        keys::END,
        keys::DELETE,
        keys::BACKSPACE,
        F5,
    ] {
        assert!(!after(&[key(usage)]), "{usage} writes nothing");
        assert!(after(&[letter, key(usage)]), "{usage} leaves no field");
    }
    let shortcut = Key {
        control: true,
        ..letter
    };
    assert!(!after(&[letter, shortcut]), "it can open something");
    let at_sign = Key {
        alt_graph: true,
        ..letter
    };
    for usage in [keys::DIGIT_0, 0x2D, 0x38, 0x59, 0x64] {
        assert!(after(&[key(usage)]), "{usage} writes");
    }
    assert!(after(&[letter]) && after(&[at_sign]));
    assert!(!after(&[]) && !after(&[letter, key(keys::ENTER)]));
}

/// Without the Tab, a password would end up in the field for the name.
#[test]
fn a_tab_between_two_words_waits_with_them() {
    let mut test = slow();
    let words = [keys::A, keys::TAB, keys::A + 1, keys::A + 2];
    for usage in words {
        test.key(key(usage), at(2000));
    }
    test.took(1).unwrap();
    let expected = words.map(|usage| Hand::Key(key(usage)));
    // The second word waits until it is clear that something came of the Tab.
    assert_eq!(hands(&mut test, at(9000)), expected[..2]);
    test.took(3).unwrap();
    assert_eq!(hands(&mut test, at(9000)), expected[2..]);
    // Impatient ones never arrive later, and neither does what would press something.
    let mut test = slow();
    for usage in [keys::A, keys::TAB, keys::TAB, keys::SPACE, keys::A] {
        test.key(key(usage), at(2000));
    }
    test.took(1).unwrap();
    let expected = [keys::A, keys::TAB].map(|usage| Hand::Key(key(usage)));
    assert_eq!(all_hands(&mut test, at(9000)), expected);
    // And without the first Tab, the word after it does not either.
    let mut test = slow();
    for usage in [keys::TAB, keys::A, keys::TAB, keys::A, keys::SPACE] {
        test.key(key(usage), at(2000));
    }
    test.took(1).unwrap();
    assert_eq!(all_hands(&mut test, at(9000)), []);
    assert_eq!(test.news(at(9000)), Some(Hands::Slow));
    assert_eq!(test.news(at(9000)), Some(Hands::MissedKey));
}

/// Otherwise the person waits for a computer that waits for them.
#[test]
fn what_was_too_slow_to_leave_is_said_when_the_connection_works_again() {
    type Act = fn(&mut Operating);
    let click: Act = |test| {
        point(test, (5, 5), true, at(2000));
        point(test, (5, 5), false, at(2000));
    };
    let enter: Act = |test| test.key(key(keys::ENTER), at(2000));
    for (act, expected) in [(click, Hands::MissedClick), (enter, Hands::MissedKey)] {
        let mut test = slow();
        test.key(key(keys::A), at(2000));
        act(&mut test);
        test.key(key(keys::A), at(2000));
        assert_eq!(test.news(at(2000)), Some(Hands::Slow));
        test.took(1).unwrap();
        assert_eq!(test.news(at(2100)), Some(expected));
        // The letter before it arrives, but it does not answer this.
        assert_eq!(hands(&mut test, at(2100)).len(), 1);
        test.took(2).unwrap();
        assert_eq!(test.news(at(2200)), None);
        test.key(key(keys::ENTER), at(2300));
        leaving(&mut test, at(2300));
        test.took(3).unwrap();
        assert_eq!(test.news(at(2300)), Some(Hands::Fine));
    }
}

/// It waited here, and nobody has looked at how it goes until then.
#[test]
fn what_waited_too_long_here_was_slow_and_is_missed() {
    type Act = fn(&mut Operating);
    let press: Act = |test| point(test, (5, 5), true, at(1000));
    let enter: Act = |test| test.key(key(keys::ENTER), at(1000));
    for (act, expected) in [(press, Hands::MissedClick), (enter, Hands::MissedKey)] {
        let mut test = operating();
        act(&mut test);
        assert_eq!(leaving(&mut test, at(2000)), []);
        assert_eq!(test.news(at(2000)), Some(Hands::Slow));
        assert_eq!(test.news(at(2000)), Some(expected));
        assert_eq!(test.news(at(2000)), None);
    }
    // One letter too many.
    let mut test = slow();
    for _ in 0..=MOST_WAITING {
        test.key(key(keys::A), at(2000));
    }
    test.took(1).unwrap();
    leaving(&mut test, at(2000));
    assert_eq!(test.news(at(2000)), Some(Hands::Slow));
    assert_eq!(test.news(at(2000)), Some(Hands::MissedPart));
}

#[test]
fn only_so_many_letters_wait() {
    let mut test = operating();
    test.wheel(1, at(1000));
    leaving(&mut test, at(1000));
    for number in 0..200 {
        test.key(key(number % 20 + keys::A), at(3000));
    }
    test.took(1).unwrap();
    let all = hands(&mut test, at(3000));
    assert_eq!(all.len(), MOST_WAITING);
    let expected = (0..).map(|number| Hand::Key(key(number % 20 + keys::A)));
    assert!(all.into_iter().eq(expected.take(MOST_WAITING)), "the first");
}

#[test]
fn the_end_of_a_press_leaves_also_when_it_is_slow() {
    for lets_go in [false, true] {
        let mut test = operating();
        point(&mut test, (5, 5), true, at(1000));
        leaving(&mut test, at(1000));
        for usage in keys::A..keys::A + 5 {
            test.key(key(usage), at(2100));
        }
        // Without its places, the other side would let go.
        assert_eq!(hands(&mut test, at(2100)), [pointer(5, 5, true)]);
        let end = if lets_go {
            test.leave(at(2200));
            Hand::LetGo
        } else {
            point(&mut test, (7, 5), false, at(2200));
            pointer(7, 5, false)
        };
        assert_eq!(hands(&mut test, at(2200)), [end]);
        test.took(3).unwrap();
        // Then the letters, but not after a click that nobody ended.
        let letters = if lets_go { 0 } else { 5 };
        assert_eq!(leaving(&mut test, at(2300)).len(), letters);
    }
}

/// The network takes nothing for a while. What is too old by then never leaves.
#[test]
fn a_click_that_waited_too_long_here_is_gone_with_its_end() {
    let mut test = operating();
    point(&mut test, (4, 5), false, at(1000));
    point(&mut test, (5, 5), true, at(1000));
    point(&mut test, (6, 5), true, at(1000));
    point(&mut test, (6, 5), false, at(1900));
    test.key(key(keys::A), at(1900));
    test.key(key(keys::ENTER), at(1900));
    // Only the press is too old. But the end of nothing does not leave, and the keys were
    // for what it would have chosen.
    assert_eq!(test.news(at(2000)), Some(Hands::Slow));
    assert_eq!(hands(&mut test, at(2000)), []);
    // Still held when it is dropped.
    let mut test = operating();
    point(&mut test, (5, 5), true, at(1000));
    assert_eq!(leaving(&mut test, at(2000)), []);
    point(&mut test, (9, 5), true, at(2000));
    assert_eq!(leaving(&mut test, at(5000)), []);
    point(&mut test, (9, 5), false, at(5000));
    assert_eq!(leaving(&mut test, at(5000)), []);
    point(&mut test, (9, 5), true, at(5000));
    assert_eq!(hands(&mut test, at(5000)), [pointer(9, 5, true)]);
}

#[test]
fn a_covered_view_lets_the_button_go_and_presses_nothing() {
    let mut test = operating();
    point(&mut test, (5, 5), true, at(1000));
    leaving(&mut test, at(1000));
    point(&mut test, (6, 5), true, at(1000));
    test.leave(at(1100));
    test.leave(at(1100));
    point(&mut test, (7, 5), true, at(1200));
    assert_eq!(hands(&mut test, at(1200)), [Hand::LetGo]);
    assert_eq!(leaving(&mut test, at(9000)), [], "it is not held any more");
    // The other side has to hear that it is up, or the next press would do nothing there.
    test.took(2).unwrap();
    test.point(Some((99, 99)), false, false, at(9000));
    assert_eq!(hands(&mut test, at(9000)), [pointer(5, 5, false)]);
    point(&mut test, (5, 5), true, at(9100));
    assert_eq!(hands(&mut test, at(9100)), [pointer(5, 5, true)]);
    // Without a button that is down, there is nothing to say.
    let mut test = operating();
    test.leave(at(1000));
    assert_eq!(leaving(&mut test, at(1000)), []);
}

#[test]
fn a_press_that_began_elsewhere_is_not_for_the_other_computer() {
    // Beside the picture, and dragged onto it.
    let mut test = operating();
    test.point(Some((0, 0)), false, true, at(1000));
    point(&mut test, (5, 5), true, at(1000));
    point(&mut test, (5, 5), false, at(1000));
    assert_eq!(leaving(&mut test, at(1000)), []);
    // While something else was in front.
    test.ignore(true);
    point(&mut test, (5, 5), true, at(1000));
    assert_eq!(leaving(&mut test, at(1000)), []);
    test.ignore(false);
    // One that began on it ends at the nearest place.
    point(&mut test, (5, 5), true, at(1000));
    test.point(Some((99, 0)), false, false, at(1000));
    let expected = [pointer(5, 5, true), pointer(99, 0, false)];
    assert_eq!(hands(&mut test, at(1000)), expected);
    // The window has just changed its size, so nobody knows what is there.
    assert_eq!(test.news(at(1000)), None);
    test.point(None, true, true, at(1000));
    test.point(None, true, false, at(1000));
    assert_eq!(leaving(&mut test, at(1000)), []);
    assert_eq!(test.news(at(1000)), Some(Hands::MissedClick));
}

#[test]
fn the_person_reads_what_was_missed_until_something_works() {
    let mut test = operating();
    let click = |test: &mut Operating, missed: Option<Missed>| {
        point(test, (5, 5), true, at(500));
        point(test, (5, 5), false, at(500));
        let count = leaving(test, at(500)).last().unwrap().0;
        missed.into_iter().for_each(|missed| test.missed(missed));
        test.took(count - 1).unwrap();
        test.took(count).unwrap();
    };
    click(&mut test, None);
    assert_eq!(test.news(at(500)), None, "it is fine from the beginning");
    // It comes again for each one.
    for _ in 0..2 {
        click(&mut test, Some(Missed::Click));
        assert_eq!(test.news(at(500)), Some(Hands::MissedClick));
        assert_eq!(test.news(at(500)), None);
    }
    // Otherwise nobody could read it.
    point(&mut test, (9, 9), false, at(500));
    test.wheel(1, at(500));
    leaving(&mut test, at(500));
    test.took(test.count).unwrap();
    assert_eq!(test.news(at(500)), None);
    test.key(key(keys::ENTER), at(500));
    leaving(&mut test, at(500));
    test.missed(Missed::Key);
    test.took(test.count).unwrap();
    assert_eq!(test.news(at(500)), Some(Hands::MissedKey));
    click(&mut test, None);
    assert_eq!(test.news(at(500)), Some(Hands::Fine));
}

/// The person reads another reason then, so the connection has to be fine before.
#[test]
fn a_late_answer_is_not_what_the_connection_has_dropped() {
    let mut test = operating();
    test.key(key(keys::ENTER), at(1000));
    leaving(&mut test, at(1000));
    assert_eq!(test.news(at(2000)), Some(Hands::Slow));
    test.missed(Missed::Key);
    test.took(1).unwrap();
    assert_eq!(test.news(at(2100)), Some(Hands::Fine));
    assert_eq!(test.news(at(2100)), Some(Hands::MissedKey));
    assert_eq!(test.news(at(2100)), None);
}

#[test]
fn a_hand_there_is_what_the_person_reads() {
    let mut test = operating();
    test.wheel(1, at(500));
    leaving(&mut test, at(500));
    test.hand_there(true);
    assert_eq!(test.news(at(500)), Some(Hands::HandThere));
    assert_eq!(test.news(at(5000)), None, "and not that it is slow");
    test.missed(Missed::HandThere);
    test.took(1).unwrap();
    assert_eq!(test.news(at(5000)), None);
    test.hand_there(false);
    assert_eq!(test.news(at(5000)), Some(Hands::Fine), "nothing is missing");
}

/// Somebody there can have clicked into another field meanwhile.
#[test]
fn whoever_wrote_while_somebody_was_there_has_to_click_again() {
    let write: Act = |test, now| test.key(key(keys::A), now);
    for act in [write, TO_THE_FIELD[0].0, CLICK] {
        for has_left in [true, false] {
            let mut test = operating();
            if has_left {
                act(&mut test, at(500));
                leaving(&mut test, at(500));
                test.hand_there(true);
            } else {
                test.hand_there(true);
                act(&mut test, at(500));
                leaving(&mut test, at(500));
            }
            if test.count > 0 {
                test.missed(Missed::HandThere);
                test.took(test.count).unwrap();
            }
            // The person still writes, and it is over right then.
            test.key(key(keys::A), at(600));
            assert_eq!(leaving(&mut test, at(600)), []);
            assert_eq!(test.news(at(600)), Some(Hands::HandThere));
            test.hand_there(false);
            assert_eq!(test.news(at(2600)), Some(Hands::MissedPart));
            type_word(&mut test, at(2700));
            assert_eq!(leaving(&mut test, at(2700)), []);
            assert_works_after(&mut test, CLICK, at(2800));
        }
    }
}

#[test]
fn an_answer_for_what_never_left_makes_no_sense() {
    let mut test = operating();
    assert!(test.took(0).is_ok() && test.took(1).is_err());
    test.key(key(keys::A), at(500));
    assert!(test.took(1).is_err(), "it is still here");
    leaving(&mut test, at(500));
    assert!(test.took(u32::MAX).is_err());
    assert!(test.took(1).is_ok() && test.took(1).is_ok() && test.took(0).is_ok());
}

/// Everything that leaves if the other side answers each time.
fn all_hands(test: &mut Operating, now: Duration) -> Vec<Hand> {
    let mut all = Vec::new();
    loop {
        let some = hands(test, now);
        if some.is_empty() {
            return all;
        }
        all.extend(some);
        test.took(test.count).unwrap();
    }
}

fn type_word(test: &mut Operating, now: Duration) {
    for usage in [keys::A, keys::A + 1, keys::SPACE, keys::A] {
        test.key(key(usage), now);
    }
}

/// Letters leave again after this, as soon as something came of it, and the person reads
/// that all is fine.
#[track_caller]
fn assert_works_after(test: &mut Operating, act: Act, now: Duration) {
    act(test, now);
    type_word(test, now);
    let first = hands(test, now);
    let writes = |hand: &Hand| matches!(hand, Hand::Key(key) if !key.is_aimed());
    assert!(!first.is_empty() && !first.iter().any(writes), "{first:?}");
    test.took(test.count).unwrap();
    assert_eq!(all_hands(test, now).len(), 4);
    assert_eq!(test.news(now), Some(Hands::Fine));
}

/// What a person does at this time.
type Act = fn(&mut Operating, Duration);

const CLICK: Act = |test, now| {
    point(test, (5, 5), true, now);
    point(test, (5, 5), false, now);
};
const TO_THE_FIELD: [(Act, Missed); 4] = [
    (|test, now| test.key(key(keys::TAB), now), Missed::Key),
    (|test, now| test.key(key(keys::ENTER), now), Missed::Key),
    (|test, now| test.key(key(keys::DOWN), now), Missed::Key),
    (CLICK, Missed::Click),
];

fn said_for(missed: Missed) -> Hands {
    match missed {
        Missed::Click => Hands::MissedClick,
        _ => Hands::MissedKey,
    }
}

/// A password would end up in clear text in the field that had the focus before.
#[test]
fn after_a_click_or_a_key_that_was_refused_no_letter_counts() {
    for (act, missed) in TO_THE_FIELD {
        for (again, missed_again) in TO_THE_FIELD {
            for knows in [false, true] {
                let mut test = operating();
                test.key(key(keys::A), at(500));
                act(&mut test, at(500));
                let left = hands(&mut test, at(500)).len() as u32;
                if !knows {
                    // Typed at once, before anybody can know.
                    type_word(&mut test, at(510));
                    assert_eq!(leaving(&mut test, at(510)), []);
                }
                test.missed(missed);
                test.took(2).unwrap();
                test.took(left).unwrap();
                let said = said_for(missed);
                assert_eq!(test.news(at(520)), Some(said));
                type_word(&mut test, at(530));
                assert_eq!(leaving(&mut test, at(530)), []);
                assert_eq!(test.news(at(530)), None, "it still stands there");
                // Refused once more.
                again(&mut test, at(540));
                type_word(&mut test, at(540));
                leaving(&mut test, at(540));
                test.missed(missed_again);
                test.took(test.count).unwrap();
                assert_eq!(test.news(at(540)), Some(said_for(missed_again)));
                assert_eq!(leaving(&mut test, at(540)), []);
                assert_works_after(&mut test, again, at(550));
            }
        }
    }
}

/// The same if it never left, or waited here for too long.
#[test]
fn after_a_click_or_a_key_that_was_dropped_no_letter_counts() {
    for (act, missed) in TO_THE_FIELD {
        for is_late in [false, true] {
            let mut test = operating();
            test.wheel(1, at(400));
            let end = if is_late {
                // The connection takes nothing for a while.
                test.key(key(keys::HOME), at(500));
                act(&mut test, at(500));
                at(1500)
            } else {
                leaving(&mut test, at(400));
                test.key(key(keys::HOME), at(1400));
                act(&mut test, at(1400));
                at(1400)
            };
            type_word(&mut test, end);
            if !is_late {
                assert_eq!(leaving(&mut test, end), []);
                test.took(1).unwrap();
            }
            // Only the letter before it. Wheel and movements collect nothing.
            let left = all_hands(&mut test, end);
            assert_eq!(left, [Hand::Key(key(keys::HOME))], "{is_late}");
            assert_eq!(test.news(end), Some(Hands::Slow));
            assert_eq!(test.news(end), Some(said_for(missed)));
            type_word(&mut test, end);
            assert_eq!(leaving(&mut test, end), []);
            assert_works_after(&mut test, act, end);
        }
    }
}

/// The window can take it for a letter, into the wrong field.
#[test]
fn a_space_makes_up_for_nothing_but_a_space() {
    let space: Act = |test, now| test.key(key(keys::SPACE), now);
    for (act, missed) in TO_THE_FIELD {
        let mut test = operating();
        act(&mut test, at(500));
        leaving(&mut test, at(500));
        // It comes before the answer.
        space(&mut test, at(500));
        assert_eq!(leaving(&mut test, at(500)), []);
        test.missed(missed);
        test.took(test.count).unwrap();
        test.news(at(500)).unwrap();
        space(&mut test, at(500));
        type_word(&mut test, at(500));
        assert_eq!(leaving(&mut test, at(500)), []);
        assert_works_after(&mut test, act, at(500));
    }
    // The person wanted to press something with it, and does so again.
    let mut test = operating();
    space(&mut test, at(500));
    type_word(&mut test, at(500));
    assert_eq!(leaving(&mut test, at(500)).len(), 1);
    test.missed(Missed::Key);
    test.took(1).unwrap();
    assert_eq!(test.news(at(500)), Some(Hands::MissedKey));
    assert_works_after(&mut test, space, at(500));
    // With a Tab after it, that one is missing as well.
    let mut test = operating();
    space(&mut test, at(500));
    test.key(key(keys::TAB), at(500));
    test.key(key(keys::A), at(500));
    assert_eq!(leaving(&mut test, at(500)).len(), 2);
    test.missed(Missed::Key);
    test.took(1).unwrap();
    test.missed(Missed::Key);
    test.took(2).unwrap();
    assert_eq!(test.news(at(500)), Some(Hands::MissedKey));
    space(&mut test, at(500));
    assert_eq!(leaving(&mut test, at(500)), []);
}

/// Something came of it, but not of the one before it, so it led somewhere else.
#[test]
fn a_key_makes_up_only_for_what_the_person_knew() {
    let mut test = operating();
    test.key(key(keys::TAB), at(500));
    test.key(key(keys::TAB), at(500));
    type_word(&mut test, at(500));
    assert_eq!(leaving(&mut test, at(500)).len(), 2);
    test.missed(Missed::Key);
    test.took(1).unwrap();
    assert_eq!(test.news(at(500)), Some(Hands::MissedKey));
    test.took(2).unwrap();
    assert_eq!(leaving(&mut test, at(500)), []);
    assert_eq!(test.news(at(500)), None);
    // A click leads to its own place, whatever was before it.
    let mut test = operating();
    test.key(key(keys::TAB), at(500));
    type_word(&mut test, at(500));
    point(&mut test, (5, 5), true, at(500));
    point(&mut test, (5, 5), false, at(500));
    test.key(key(keys::A), at(500));
    assert_eq!(leaving(&mut test, at(500)).len(), 1);
    test.missed(Missed::Key);
    test.took(1).unwrap();
    let expected = [
        pointer(5, 5, true),
        pointer(5, 5, false),
        Hand::Key(key(keys::A)),
    ];
    assert_eq!(all_hands(&mut test, at(500)), expected);
}

/// The other side can take the button down and refuse its end.
#[test]
fn a_press_without_its_end_leads_nowhere() {
    let mut test = operating();
    point(&mut test, (5, 5), true, at(500));
    leaving(&mut test, at(500));
    test.took(1).unwrap();
    // Written with the button still down, for longer than a slow connection takes.
    type_word(&mut test, at(510));
    for ms in [510, 1100, 1700, 2300] {
        let left = hands(&mut test, at(ms));
        assert!(
            left.iter().all(|hand| *hand == pointer(5, 5, true)),
            "{left:?}"
        );
        test.took(test.count).unwrap();
        assert_eq!(test.news(at(ms)), None, "nothing is slow");
    }
    point(&mut test, (5, 5), false, at(2310));
    assert_eq!(hands(&mut test, at(2310)), [pointer(5, 5, false)]);
    test.missed(Missed::Click);
    test.took(test.count).unwrap();
    assert_eq!(leaving(&mut test, at(2310)), []);
    assert_eq!(test.news(at(2310)), Some(Hands::MissedClick));
    assert_works_after(&mut test, CLICK, at(2320));

    // A card of this computer came above it, so nobody ended the click.
    point(&mut test, (5, 5), true, at(2400));
    leaving(&mut test, at(2400));
    test.leave(at(2410));
    point(&mut test, (5, 5), false, at(2420));
    leaving(&mut test, at(2420));
    test.took(test.count).unwrap();
    assert_eq!(test.news(at(2420)), Some(Hands::MissedClick));
    type_word(&mut test, at(2430));
    assert_eq!(leaving(&mut test, at(2430)), []);
    assert_works_after(&mut test, CLICK, at(2440));
}

/// The place is still the right one, so a click again would make no sense.
#[test]
fn a_text_with_a_hole_goes_on_only_after_the_person_knows() {
    let mut test = slow();
    for _ in 0..=MOST_WAITING {
        test.key(key(keys::A), at(2000));
    }
    type_word(&mut test, at(2000));
    test.took(1).unwrap();
    // The connection is fine again, and the person has not read it yet.
    type_word(&mut test, at(2100));
    assert_eq!(all_hands(&mut test, at(2100)).len(), MOST_WAITING);
    assert_eq!(test.news(at(2100)), Some(Hands::Slow));
    assert_eq!(test.news(at(2100)), Some(Hands::MissedPart));
    type_word(&mut test, at(2200));
    assert_eq!(all_hands(&mut test, at(2200)).len(), 4);
    assert_eq!(test.news(at(2200)), Some(Hands::Fine));

    // Enter would send that text, so it is lost as well, and then it needs another one.
    let mut test = slow();
    for _ in 0..=MOST_WAITING {
        test.key(key(keys::A), at(2000));
    }
    test.took(1).unwrap();
    test.key(key(keys::ENTER), at(2100));
    assert_eq!(all_hands(&mut test, at(2100)).len(), MOST_WAITING);
    assert_eq!(test.news(at(2100)), Some(Hands::Slow));
    assert_eq!(test.news(at(2100)), Some(Hands::MissedKey));
    type_word(&mut test, at(2200));
    assert_eq!(leaving(&mut test, at(2200)), []);
}

/// Before that, it could be one with the button down at a wrong place.
#[test]
fn no_place_overtakes_its_press() {
    let mut test = operating();
    point(&mut test, (1, 1), false, at(500));
    test.key(key(keys::TAB), at(500));
    test.key(key(keys::A), at(500));
    leaving(&mut test, at(500));
    point(&mut test, (5, 5), true, at(600));
    point(&mut test, (9, 5), true, at(600));
    for ms in [600, 1100, 1300] {
        assert_eq!(leaving(&mut test, at(ms)), []);
        assert!(test.rest(at(ms)) != Some(Duration::ZERO));
    }
    test.took(2).unwrap();
    let expected = [Hand::Key(key(keys::A)), pointer(5, 5, true)];
    assert_eq!(hands(&mut test, at(1300)), expected);
    test.took(4).unwrap();
    assert_eq!(hands(&mut test, at(1300)), [pointer(9, 5, true)]);
}

/// A quick person with a good connection: 40 ms to the other side and back.
#[test]
fn fast_typing_over_tabs_and_clicks_loses_nothing() {
    let mut test = operating();
    let mut typed = Vec::new();
    let mut heard = Vec::new();
    let mut answers = VecDeque::new();
    for ms in 500..60_500 {
        let now = at(ms);
        if ms % 30 == 0 && ms < 60_000 {
            let number = ms / 30;
            let usage = match number % 9 {
                4 => keys::SPACE,
                8 => keys::TAB,
                rest => keys::A + rest as u8,
            };
            if number % 50 == 8 {
                point(&mut test, (5, 5), true, now);
                point(&mut test, (5, 5), false, now);
            } else {
                test.key(key(usage), now);
                typed.push(key(usage));
            }
        }
        while let Some((_, count)) = answers.pop_front_if(|(time, _)| *time <= ms) {
            test.took(count).unwrap();
        }
        for (count, _, hand) in leaving(&mut test, now) {
            answers.push_back((ms + 40, count));
            if let Hand::Key(key) = hand {
                heard.push(key);
            }
        }
        assert_eq!(test.news(now), None, "{ms}");
    }
    assert_eq!(heard, typed);
}

/// Numbers that are the same in each run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) % end
    }
}

/// Whatever the person, the picture and the connection do: the other side only hears of
/// presses that the person made, at the place where they made them, and each one ends.
#[test]
fn no_press_that_nobody_made_and_no_letter_twice() {
    let (mut arrived, mut ended, mut written) = (0, 0, 0);

    for seed in 1..=300 {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
        let mut test = operating();
        let mut now = at(1000);
        let mut is_down = false;
        // Presses, ends and letters that the person made, with their time.
        let (mut presses, mut ends, mut letters) = (Vec::new(), Vec::new(), Vec::new());
        // What the other side knows: whether the button is down, and whether it was let go.
        let (mut is_held, mut is_let_go) = (false, false);
        let mut last_said = now;
        let mut count = 0;
        let (mut picture, mut heard) = (1, Vec::new());
        for _ in 0..600 {
            let place = (dice.below(300) as u32, dice.below(200) as u32);
            match dice.below(16) {
                0..3 => {
                    is_down = !is_down;
                    let list = if is_down { &mut presses } else { &mut ends };
                    list.push((place, now));
                    point(&mut test, place, is_down, now);
                }
                3..6 => point(&mut test, place, is_down, now),
                6 if dice.below(4) == 0 => test.leave(now),
                7 | 8 => {
                    let letter = key(keys::A + dice.below(26) as u8);
                    letters.push(letter);
                    test.key(letter, now);
                }
                9 => test.key(key(keys::ENTER), now),
                10 => {
                    picture += 1;
                    let scene = scene(picture.into(), dice.below(3) == 0);
                    test.in_front(Some((picture, scene)), now);
                }
                11 | 12 => now += at(dice.below(300)),
                13 if dice.below(6) == 0 => now += at(1500),
                _ => {
                    let _ = test.took(dice.below(u64::from(count) + 1) as u32);
                    if dice.below(3) == 0 {
                        test.took(count).unwrap();
                    }
                }
            }
            // Sometimes the connection takes nothing.
            if dice.below(4) == 0 {
                continue;
            }
            for (number, cited, hand) in leaving(&mut test, now) {
                assert_eq!(number, count + 1);
                count = number;
                assert!(cited <= picture);
                match hand {
                    Hand::Pointer { x, y, pressed } => {
                        assert!(!(pressed && is_let_go), "{seed}: up comes first");
                        if pressed && !is_held {
                            let made = presses.iter().rfind(|it| it.0 == (x, y));
                            let (_, made) = made.expect("the person made it");
                            assert!(now - *made < SLOW, "{seed}: it is late");
                            arrived += 1;
                        }
                        if !pressed && is_held {
                            assert!(ends.iter().any(|it| it.0 == (x, y)));
                            ended += 1;
                        }
                        (is_held, is_let_go) = (pressed, false);
                    }
                    Hand::LetGo => (is_held, is_let_go) = (false, true),
                    Hand::Key(key) if key.usage != keys::ENTER => heard.push(key),
                    _ => {}
                }
                last_said = now;
            }
            assert!(
                !is_held || now - last_said < HELD,
                "{seed}: it would let go"
            );
            assert!(!is_held || is_down, "{seed}: nothing stays down");
        }
        written += heard.len();
        let mut all = letters.iter();
        assert!(heard.iter().all(|one| all.any(|it| it == one)), "{seed}");
    }
    assert!(arrived > 3000 && ended > 1000, "{arrived} {ended}");
    // Many are lost with a click before them, because this connection is slow very often.
    assert!(written > 5000, "{written}");
}

/// Where letters go: the last click, and all keys since then.
type Field = Vec<usize>;

/// Aimed keys, spaces and letters. They look the same again only after a long time.
fn nth_key(kind: usize, number: usize) -> Key {
    const AIMED: [u8; 4] = [keys::TAB, keys::ENTER, keys::DOWN, keys::UP];
    Key {
        usage: match kind {
            0 => AIMED[number / 32 % AIMED.len()],
            1 => keys::SPACE,
            _ => keys::A + (number % 25) as u8,
        },
        shift: number & 1 != 0,
        alt_graph: number & 2 != 0,
        caps_lock: number & 4 != 0,
        control: number & 8 != 0,
        // With only one of both, a letter would be a shortcut.
        alt: number & if kind == 2 { 8 } else { 16 } != 0,
    }
}

/// What the person believes about it.

#[derive(Clone, Debug, PartialEq, Eq)]
enum Belief {
    At(Field),
    /// They have read that something is missing, and have done nothing since.
    Lost,
    /// They have looked where it is, and pressed a key.
    Somewhere,
}

/// Nobody can say what the connection and the window there do. Letters arrive where the
/// person meant them, or not at all.
#[test]
fn no_letter_arrives_in_a_field_that_nobody_meant() {
    let (mut written, mut lost, mut told) = (0, 0, 0);
    for seed in 1..=2000 {
        let mut dice = Dice(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
        let mut test = operating();
        let mut now = at(1000);
        let mut belief = Belief::At(Vec::new());
        let mut is_down = false;
        let mut made = 0;
        // What the person did and has not left, and where they believed to be then.
        let mut keys_made: VecDeque<(Key, usize, Belief)> = VecDeque::new();
        let mut counts = [0; 3];
        let mut presses = Vec::new();
        // At the other side: the field, and the press with the button down.
        let mut field = Field::new();
        let mut held = None;
        let mut answers: VecDeque<(u32, Option<Missed>)> = VecDeque::new();
        let refuses = 2 + dice.below(12);
        let mut said = Hands::Fine;
        for _ in 0..400 {
            made += 1;
            match dice.below(20) {
                0..3 => {
                    is_down = !is_down;
                    if is_down {
                        presses.push(made);
                        belief = Belief::At(vec![made]);
                    }
                    point(&mut test, (made as u32, 0), is_down, now);
                }
                // Something covers the view, so nothing comes of the button that is down.
                3 => test.leave(now),
                4..13 => {
                    // Nobody presses a space who has just read that something is missing.
                    let kind = match dice.below(12) {
                        0..3 => 0,
                        3 if belief != Belief::Lost => 1,
                        _ => 2,
                    };
                    let key = nth_key(kind, counts[kind]);
                    counts[kind] += 1;
                    if kind == 0 {
                        match &mut belief {
                            Belief::At(field) => field.push(made),
                            belief => *belief = Belief::Somewhere,
                        }
                    }
                    keys_made.push_back((key, made, belief.clone()));
                    test.key(key, now);
                }
                13 => test.wheel(1, now),
                14 | 15 => now += at(dice.below(300)),
                16 if dice.below(10) == 0 => now += at(1500),
                _ => {
                    // One answer can be for several, with the first reason.
                    let count = dice.below(answers.len() as u64 + 1) as usize;
                    let some: Vec<_> = answers.drain(..count).collect();
                    if let Some(missed) = some.iter().find_map(|(_, missed)| *missed) {
                        test.missed(missed);
                    }
                    if let Some((count, _)) = some.last() {
                        test.took(*count).unwrap();
                    }
                }
            }
            if dice.below(4) == 0 {
                continue;
            }
            let mut left = leaving(&mut test, now);
            left.reverse();
            while let Some((count, _, hand)) = left.pop() {
                let is_refused = dice.below(refuses) == 0;
                let mut missed = None;
                match hand {
                    Hand::Key(key) => {
                        let (made, meant) = loop {
                            let one = keys_made.pop_front().expect("somebody made it");
                            if one.0 == key {
                                break (one.1, one.2);
                            }
                            lost += 1;
                        };
                        if key.is_aimed() && is_refused {
                            missed = Some(Missed::Key);
                        } else if key.is_aimed() && key.usage != keys::SPACE {
                            field.push(made);
                        } else {
                            written += 1;
                            match meant {
                                Belief::At(meant) => assert_eq!(field, meant, "{seed}"),
                                Belief::Lost => panic!("{seed}: nobody knows where it goes"),
                                Belief::Somewhere => {}
                            }
                        }
                    }
                    Hand::Pointer { x, pressed, .. } => match (held, pressed) {
                        (None, true) => {
                            assert!(presses.contains(&(x as usize)), "somebody made it");
                            held = Some((x as usize, is_refused));
                            missed = is_refused.then_some(Missed::Click);
                        }
                        (Some((made, was_refused)), false) => {
                            held = None;
                            if !was_refused && is_refused {
                                missed = Some(Missed::Click);
                            } else if !was_refused {
                                field = vec![made];
                            }
                        }
                        _ => {}
                    },
                    Hand::LetGo => held = None,
                    Hand::Wheel(_) => {}
                }
                answers.push_back((count, missed));
            }
            while let Some(news) = test.news(now) {
                let is_hole = news == Hands::MissedPart && said == Hands::Slow;
                if !is_hole && !matches!(news, Hands::Slow | Hands::Fine) {
                    told += 1;
                    belief = Belief::Lost;
                }
                said = news;
            }
        }
    }
    let all = [written, lost, told];
    assert!(all.iter().all(|one| *one > 20_000), "{all:?}");
}
