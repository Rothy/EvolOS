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

/// Ten impatient clicks never arrive later, but letters do, once and in their order.
#[test]
fn a_slow_connection_collects_no_clicks() {
    let mut test = operating();
    test.key(key(keys::A), at(1000));
    assert_eq!(leaving(&mut test, at(1000)).len(), 1);
    assert_eq!(test.rest(at(1000)), Some(at(1000)));
    assert_eq!(test.news(at(1999)), None);
    assert_eq!(test.news(at(2000)), Some(Hands::Slow));
    let mut typed = Vec::new();
    for round in 0..10 {
        let now = at(2000 + 10 * round);
        point(&mut test, (5, 5), true, now);
        point(&mut test, (6, 5), true, now);
        point(&mut test, (6, 5), false, now);
        test.key(key(keys::ENTER), now);
        test.wheel(1, now);
        for usage in [keys::A + round as u8, keys::SPACE, keys::SPACE] {
            test.key(key(usage), now);
            typed.push(Hand::Key(key(usage)));
        }
        assert_eq!(leaving(&mut test, now), []);
    }
    // A space after a click would press something.
    point(&mut test, (5, 5), true, at(2100));
    point(&mut test, (5, 5), false, at(2100));
    test.key(key(keys::SPACE), at(2100));
    assert_eq!(test.news(at(2100)), None, "it has said so");
    test.took(1).unwrap();
    assert_eq!(hands(&mut test, at(9000)), typed);
    // Nothing came of the space, and the person has to hear it.
    assert_eq!(test.news(at(9000)), Some(Hands::MissedKey));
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
    assert_eq!(hands(&mut test, at(9000)), expected);
    // Impatient ones never arrive later, and neither does what would press something.
    let mut test = slow();
    for usage in [keys::TAB, keys::A, keys::TAB, keys::TAB, keys::SPACE] {
        test.key(key(usage), at(2000));
    }
    test.took(1).unwrap();
    let expected = [keys::A, keys::TAB].map(|usage| Hand::Key(key(usage)));
    assert_eq!(hands(&mut test, at(9000)), expected);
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
        // The letters around it arrive, but they do not answer this.
        assert_eq!(hands(&mut test, at(2100)).len(), 2);
        test.took(3).unwrap();
        assert_eq!(test.news(at(2200)), None);
        test.key(key(keys::ENTER), at(2300));
        leaving(&mut test, at(2300));
        test.took(4).unwrap();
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
    assert_eq!(test.news(at(2000)), Some(Hands::MissedKey));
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
        assert_eq!(leaving(&mut test, at(2300)).len(), 5, "then the letters");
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
    // Only the press is too old, and the end of nothing does not leave.
    assert_eq!(test.news(at(2000)), Some(Hands::Slow));
    let expected = [Hand::Key(key(keys::A)), Hand::Key(key(keys::ENTER))];
    assert_eq!(hands(&mut test, at(2000)), expected);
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
    test.hand_there(true);
    assert_eq!(test.news(at(500)), Some(Hands::HandThere));
    test.key(key(keys::A), at(500));
    leaving(&mut test, at(500));
    assert_eq!(test.news(at(5000)), None, "and not that it is slow");
    test.missed(Missed::HandThere);
    test.took(1).unwrap();
    assert_eq!(test.news(at(5000)), None);
    test.hand_there(false);
    assert_eq!(test.news(at(5000)), Some(Hands::Fine));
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
    let (mut arrived, mut ended) = (0, 0);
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
        assert!(letters.len() < 64 || heard.len() > 32);
        let mut all = letters.iter();
        assert!(heard.iter().all(|one| all.any(|it| it == one)), "{seed}");
    }
    assert!(arrived > 3000 && ended > 1000, "{arrived} {ended}");
}
