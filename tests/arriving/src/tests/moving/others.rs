//! Another computer is there: one that has the same list, or one from which somebody
//! operates this one.

use super::*;
use crate::{Hand, Missed, RemoteSession, What, WindowEvent, WindowRequest, tests::secrets::join};

/// The second computer has the same file of keys, and a person opened it there.
fn with_kitchen(mut home: Home) -> Home {
    join(&mut home, with_keys());
    home.seat = 1;
    open_keys(&mut home);
    home.seat = 0;
    home
}

/// It has no line to a device, and the password stays where it is.
#[test]
fn another_computer_sees_and_changes_the_rules_and_moves_nothing() {
    let mut home = with_kitchen(shed());
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    assert_eq!(home.until_the_end(3 * TURN), MoveEnd::Done);
    // This one has its tag, and nobody agreed to move it.
    tag(&mut home, &[3]);
    home.pass(Duration::from_secs(60));

    home.seat = 1;
    open_page(&mut home);
    home.wait_for("Room: Shed: Harbour", 0);
    home.wait_for("3 of 4 are in it", 0);
    home.wait_for(
        "To move the other one, open this page on the computer that keeps your list.",
        0,
    );
    for button in [
        "Change",
        "Remove",
        "Another Wi-Fi for a group",
        "Open its page",
    ] {
        assert!(home.pc().place_of(button).is_some(), "{button}");
    }
    for button in ["Move it", "Move the other one", "Type the password again"] {
        assert_eq!(home.pc().place_of(button), None, "{button}");
    }
    // Nobody types a password here for a device that is somewhere else.
    home.click("Another Wi-Fi for a group");
    home.click(GROUP);
    home.wait_for(NAME, 0);
    home.never_says("Type the password");
    assert_eq!(home.pc().place_of("A Wi-Fi that is not here"), None);
    home.assert_rest();
    let last = home.pcs[0].moving().cloned();
    assert_eq!(home.moving(), last.as_ref(), "both people see it");
    assert_eq!(home.end(), Some(MoveEnd::Done));

    // Now it keeps the list. It still waits for a person.
    let kitchen = home.pcs[1].own_key();
    home.pcs[0]
        .devices
        .send(&DevicesRequest::ChangeActive(kitchen))
        .unwrap();
    home.pass(Duration::from_secs(120));
    home.assert_rest();
    assert_eq!(home.sensors[3].been, [OLD.0]);
    open_page(&mut home);
    home.wait_for("3 of 4 are in it", 120);
    home.click("Move the other one");
    home.click("Move it");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    assert_joined(&home, 3, NAME, PASSWORD);
}

/// In the middle of a move, a person in the kitchen gives one of the devices its Wi-Fi over
/// the cable. The move counts it, and does not give it another one.
#[test]
fn a_move_leaves_out_what_is_at_the_cable_of_another_computer() {
    let mut home = with_kitchen(shed());
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    let first = home.until_told(NAME);
    let last = (0..3).rev().find(|&at| at != first).unwrap();
    home.sensors[last].forget_network();
    home.seat = 1;
    home.plug(1, last);
    home.wait_for("It is not in your Wi-Fi", 120);
    home.click("Give it");
    home.wait_for("is in your Wi-Fi again.", 90);
    home.seat = 0;
    assert_eq!(home.until_the_end(AWAY), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
    assert_eq!(home.sensors[last].been, [OLD.0, NAME]);
    assert_eq!(home.questions(), 3, "one password for each");
    home.assert_rest();
}

/// The devices go to the other computer in the middle of a move, and come back.
#[test]
fn a_move_that_a_handover_ended_can_begin_again() {
    let mut home = with_kitchen(shed());
    choose_for_shed(&mut home, NAME, None);
    move_three(&mut home, NAME);
    home.until_told(NAME);
    for (from, to) in [(0, 1), (1, 0)] {
        let next = home.pcs[to].own_key();
        let request = DevicesRequest::ChangeActive(next);
        home.pcs[from].devices.send(&request).unwrap();
        home.pass(Duration::from_secs(120));
    }
    open_page(&mut home);
    home.wait_for("1 of 3 is in it", 120);
    home.wait_for(
        "The move ended when the list of your devices went to another computer",
        0,
    );
    home.never_says("keeps your list");
    home.click("Move the other 2");
    home.click("Move them");
    assert_eq!(home.until_the_end(2 * TURN), MoveEnd::Done);
    home.assert_all_in(&[0, 1, 2], NAME, PASSWORD);
}

impl crate::pc::Pc {
    fn own_key(&self) -> PublicKey {
        let mut heard = self.heard.iter().rev();
        let own = heard.find_map(|event| match event {
            DevicesEvent::Unit(Some(unit)) => unit.managers.iter().find(|one| one.is_me),
            _ => None,
        });
        own.expect("it is in a unit").key
    }
}

/// Clicks from another computer, on what stood there in the picture with this number.
fn click_from_afar(home: &mut Home, scene: u64, text: &str) -> Option<Missed> {
    let (x, y) = home.pc().place_of(text).unwrap();
    let mut missed = None;
    for pressed in [true, false] {
        let hand = Hand::Pointer { x, y, pressed };
        let app = &mut home.pc().app;
        app.window(WindowEvent::Far {
            count: 1,
            scene,
            moved: false,
            hand,
        });
        match app.take_took() {
            Some(WindowRequest::Took { missed: one, .. }) => missed = missed.or(one),
            other => panic!("{other:?}"),
        }
    }
    home.pc().wake_chat();
    home.settle();
    missed
}

/// The person there reads what came last, and then clicks.
#[track_caller]
fn operate(home: &mut Home, text: &str) {
    home.wait_for(text, 5);
    home.pass(Duration::from_secs(1));
    let scene = home.pc().app.scene_now().number;
    assert_eq!(click_from_afar(home, scene, text), None, "{text}");
}

/// The session itself is played here, but not the clicks and what they lead to.
#[test]
fn somebody_operates_this_computer_from_another_one() {
    let mut home = shed();
    home.pc().app.device(DevicesEvent::Session(RemoteSession {
        with: "Study".into(),
        what: What::Operate,
        layout: "us".into(),
        end: None,
    }));
    home.settle();
    open_page(&mut home);
    let page = home.pc().app.scene_now().number;
    operate(&mut home, "Another Wi-Fi for a group");
    operate(&mut home, GROUP);
    operate(&mut home, NAME);
    home.wait_for(THREE, 5);
    // They clicked before the names of the devices were on their screen.
    let missed = click_from_afar(&mut home, page, "Move them");
    assert_eq!(missed, Some(Missed::Click));
    home.assert_rest();
    assert_eq!(home.questions(), 0);
    operate(&mut home, "Move them");
    let first = home.until_told(NAME);
    home.wait_for("Moving to \"Harbour\"", 5);
    operate(&mut home, "Stop");
    assert_eq!(home.until_the_end(5), MoveEnd::Stopped);
    home.wait_for("1 of 3 is in it", TURN);
    home.assert_rest();
    assert_eq!(home.who_tried(NAME), [first]);
}
