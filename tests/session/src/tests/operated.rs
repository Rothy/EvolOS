//! Mouse and keyboard of one computer at the other one, through the real main programs.

use super::*;
use crate::{Hand, Key};

fn pointer(x: u32, y: u32, pressed: bool) -> Hand {
    Hand::Pointer { x, y, pressed }
}

fn key(usage: u8) -> Key {
    Key {
        usage,
        ..Key::default()
    }
}

impl World {
    /// Somebody operates it, and has had the picture in front for long enough.
    fn operated() -> World {
        let world = World::with(What::Operate);
        crate::sleep(Duration::from_millis(150));
        world
    }

    /// The person far away. The window there is as large as the screen here.
    fn far(&mut self, event: &ToView) {
        self.chat.as_mut().unwrap().send(event).unwrap();
    }

    fn point(&mut self, x: i32, y: i32, pressed: bool) {
        self.far(&ToView::Pointer { x, y, pressed });
    }

    fn write(&mut self, usage: u8) {
        let (key, letter) = (key(usage), None);
        self.far(&ToView::Key { key, letter });
    }

    /// The button of a mouse here.
    fn button(&mut self, pressed: bool) {
        let button = InputEvent::Button { button: 0, pressed };
        self.keyboard.send(&button).unwrap();
    }

    /// What the person reads. A busy PC can look like a slow connection.
    fn news(&self) -> Vec<Hands> {
        let hands = self.hands.iter().filter(|it| **it != Hands::Slow);
        let mut all = vec![Hands::Fine];
        all.extend(hands);
        all.dedup();
        all.remove(0);
        all
    }

    /// What the window heard from far away.
    fn heard(&self) -> Vec<Hand> {
        let all = self.input.iter().filter_map(|event| match event {
            WindowEvent::Far { hand, .. } => Some(*hand),
            _ => None,
        });
        all.collect()
    }

    fn until_hand(&mut self, hand: Hand) {
        let what = format!("{hand:?}");
        self.until(&what, |world| world.heard().last() == Some(&hand));
    }

    /// Some rounds more, for something that must not come.
    fn wait(&mut self, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.turn();
            crate::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn a_click_and_a_key_go_the_whole_way_and_back() {
    let mut world = World::operated();
    assert!(world.has_frame());
    world.point(100, 90, true);
    world.point(100, 90, false);
    world.write(keys::ENTER);
    let enter = Hand::Key(key(keys::ENTER));
    world.until_hand(enter);
    let expected = [pointer(100, 90, true), pointer(100, 90, false), enter];
    assert_eq!(world.heard(), expected);
    let scene_now = world.scene;
    let far = world.input.iter().filter_map(|event| match event {
        WindowEvent::Far {
            count,
            scene,
            moved,
            ..
        } => Some((*count, *scene, *moved)),
        _ => None,
    });
    assert!(far.eq((1..4).map(|count| (count, scene_now, false))));
    // Nothing of it comes as if it were from here.
    let is_real = |event: &WindowEvent| match event {
        WindowEvent::Key(_) | WindowEvent::Wheel(_) => true,
        WindowEvent::Pointer { pressed, .. } => *pressed,
        _ => false,
    };
    assert!(!world.input.iter().any(is_real));
    assert!(world.news().is_empty(), "it is fine from the beginning");

    // The window refuses the next one, and the person hears it.
    world.missed = Some(Missed::Click);
    world.point(30, 30, true);
    world.until("the reason", |world| world.news() == [Hands::MissedClick]);
    world.missed = None;
    world.point(30, 30, false);
    world.until_hand(pointer(30, 30, false));
    // The letter was for whatever the click would have chosen.
    world.write(keys::A);
    world.wait(100);
    assert_eq!(world.heard().last(), Some(&pointer(30, 30, false)));
    // Before that, nobody can have read what is missing.
    world.wait(2000);
    world.write(keys::TAB);
    world.write(keys::A);
    world.until_hand(Hand::Key(key(keys::A)));
    world.until("the next one that works", |world| {
        world.news() == [Hands::MissedClick, Hands::Fine]
    });
    // No key, place or name.
    let log = kernel::log();
    let says_too_much = |line: &String| line.contains("30") || line.contains("Key");
    assert!(!log.iter().any(says_too_much), "{log:?}");
}

/// Nothing else happens here that would wake the display.
#[test]
fn the_next_one_comes_right_after_the_answer() {
    let mut world = World::operated();
    world.answers = false;
    for usage in keys::A..keys::A + 5 {
        world.write(usage);
    }
    for count in 1..=5 {
        world.until("the next one", |world| world.heard().len() == count);
        world.wait(20);
        assert_eq!(world.heard().len(), count, "one after the other");
        world.took(count as u32);
    }
}

#[test]
fn a_press_here_comes_after_the_one_from_far_away_was_let_go() {
    let mut world = World::operated();
    world.point(100, 90, true);
    world.until_hand(pointer(100, 90, true));
    world.button(true);
    world.button(false);
    let ends = |pressed| WindowEvent::Pointer {
        x: 100,
        y: 90,
        pressed,
    };
    world.until("the whole click here", |world| {
        world.input.ends_with(&[ends(true), ends(false)])
    });
    let press = world.input.iter().position(|event| *event == ends(true));
    let before = &world.input[..press.unwrap()];
    let let_go = before.iter().rposition(|event| {
        matches!(
            event,
            WindowEvent::Far {
                hand: Hand::LetGo,
                ..
            }
        )
    });
    let let_go = let_go.expect("first the other one is up");
    assert!(!before[..let_go].iter().any(|it| *it == ends(false)));
    world.until("that somebody is here", |world| {
        world.news() == [Hands::HandThere]
    });
    let count = world.heard().len();
    world.point(100, 90, false);
    world.write(keys::A);
    world.wait(100);
    assert_eq!(world.heard().len(), count, "a hand here goes first");
    // After two seconds, it goes on by itself.
    world.until("that nobody is here any more", |world| {
        world.news() == [Hands::HandThere, Hands::MissedPart]
    });
    // Nothing came of the click, so nobody knows where a letter would go.
    world.write(keys::A);
    world.wait(100);
    assert_eq!(world.heard().len(), count);
    world.point(100, 90, true);
    world.point(100, 90, false);
    world.write(keys::A);
    world.until_hand(Hand::Key(key(keys::A)));
    world.until("that all is fine", |world| {
        world.news() == [Hands::HandThere, Hands::MissedPart, Hands::Fine]
    });
}

#[test]
fn a_held_button_stays_down_until_the_person_lets_it_go() {
    let mut world = World::operated();
    world.point(100, 90, true);
    world.until("its place for more than two seconds", |world| {
        world.heard().len() == 6
    });
    assert!(world.heard().iter().all(|it| *it == pointer(100, 90, true)));
    // A card of the other computer covers the view.
    world.far(&ToView::Leave);
    world.until_hand(Hand::LetGo);
}

#[test]
fn the_end_with_the_button_down_presses_nothing() {
    let ends: [fn(&mut World); 4] = [
        // The person closes the view.
        |world| world.chat = None,
        // Somebody here stops it. The keys come after the button is up.
        World::stop_here,
        // The line breaks for the one that looks.
        |world| world.side(Looker).line = None,
        // The cell falls over.
        |world| world.remote = None,
    ];
    for end in ends {
        let mut world = World::operated();
        world.point(100, 90, true);
        world.until_hand(pointer(100, 90, true));
        end(&mut world);
        world.until_hand(Hand::LetGo);
        world.until("no frame", |world| !world.has_frame());
        assert!(!world.heard().contains(&pointer(100, 90, false)));
        // A mouse here still works.
        world.button(true);
        world.until("a press here", |world| {
            matches!(
                world.input.last(),
                Some(WindowEvent::Pointer { pressed: true, .. })
            )
        });
    }
}

#[test]
fn whoever_may_only_see_the_screen_does_nothing_here() {
    let mut world = World::with(What::See);
    crate::sleep(Duration::from_millis(150));
    world.point(100, 90, true);
    world.write(keys::A);
    world.far(&ToView::Wheel(1));
    world.wait(100);
    assert_eq!(world.heard(), []);

    // Also if the cell `remote` is not what it should be.
    let mut world = World::new();
    let (here, there) = Handle::channel().unwrap();
    world.display.connect(Service::Show, there).unwrap();
    let mut show: Link<ShowRequest, ShowEvent> = Link::new(here);
    for count in 1..500 {
        show.flush().unwrap();
        if !show.is_behind() {
            show.send(&request(count, pointer(9, 9, true))).unwrap();
        }
        world.turn();
    }
    world.press(keys::A);
    world.until("the display still works", |world| world.keys == 1);
    assert_eq!(world.heard(), []);
    while let Some((event, _)) = show.receive().unwrap() {
        let is_answer = matches!(event, ShowEvent::Took { .. } | ShowEvent::HandHere(_));
        assert!(!is_answer, "{event:?}");
    }
}

fn request(count: u32, hand: Hand) -> ShowRequest {
    ShowRequest::Hand {
        count,
        scene: 1,
        moved: false,
        hand,
    }
}

#[test]
fn a_flood_ends_with_a_person_here() {
    let mut world = World::new();
    let (here, there) = Handle::channel().unwrap();
    world.display.connect(Service::Operate, there).unwrap();
    let mut show: Link<ShowRequest, ShowEvent> = Link::new(here);
    // The window answers nothing at all.
    world.answers = false;
    let mut count = 0;
    let flood = |show: &mut Link<ShowRequest, ShowEvent>, count: &mut u32| {
        let _ = show.flush();
        while !show.is_behind() {
            *count += 1;
            let hand = match *count % 4 {
                0 => pointer(u32::MAX, *count, true),
                1 => Hand::LetGo,
                2 => pointer(*count % 200, 9, true),
                _ => Hand::Wheel(i32::MIN),
            };
            if show.send(&request(*count, hand)).is_err() {
                return false;
            }
        }
        true
    };
    while count < 20_000 {
        assert!(flood(&mut show, &mut count));
        world.turn();
    }
    assert!(world.heard().len() < 9, "{}", world.heard().len());
    // The sign and the way out are only for people here.
    let way_out = Key {
        control: true,
        ..key(keys::ESCAPE)
    };
    for hand in [Hand::Key(way_out), pointer(WIDTH - 9, HEIGHT - 9, true)] {
        while show.is_behind() {
            show.flush().unwrap();
            world.turn();
        }
        show.send(&request(count, hand)).unwrap();
    }
    world.wait(50);
    assert!(world.has_frame());
    world.press(keys::A);
    world.until("the key in the window", |world| world.keys == 1);
    world.stop_here();
    world.until("no frame", |world| !world.has_frame());
    let stopped = "a person stopped it here";
    assert!(kernel::log().iter().any(|line| line == stopped));
    while flood(&mut show, &mut count) {
        world.turn();
    }
}
