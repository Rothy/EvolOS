//! A person sees the screen of another computer, from the click to the picture. Both
//! screens are compared point by point.

use super::{screens::SIZE, *};
use crate::app::View;
use evolos_display::sign::Sign;
use evolos_protocol::{Choice, RemoteChoice, RemoteSide};

use RemoteSide::{Looker, Shown};

const SEE: &str = "remote: See was accepted";
const YOU_SEE_IT: &str = "You see this screen. Control + Escape leads back.";
/// While somebody sees this one as well, these keys stop that first.
const YOU_SEE_IT_TOO: &str = "You see this screen. The arrow leads back.";
const FIRST: &str = "The EvolOS that started the unit";

impl Home {
    /// On the page of the other computer.
    fn see(&mut self, at: usize) {
        self.select_screen(at);
        self.press(at, &[ENTER]);
    }

    /// Both show the unit. The first one sees the other one then.
    fn look_in(&mut self, at: usize, steps: usize, other: usize) {
        self.open_page(at, steps);
        self.see(at);
        self.assert_logged(at, SEE);
        self.assert_logged(other, "remote: begins: See");
        self.in_real_size(at);
        self.assert_same_picture(at, other);
        let is_seen = self.is_shared(at);
        self.assert_sees(at, if is_seen { YOU_SEE_IT_TOO } else { YOU_SEE_IT });
        assert!(self.is_shared(other));
    }

    /// The button for it is the last one in the header.
    fn in_real_size(&mut self, at: usize) {
        self.pass(1);
        self.press(at, &[BACK, ENTER]);
    }

    /// "Try again", "Take it over" and "Connect again" are all the first button.
    fn connect_again(&mut self, at: usize) {
        self.press(at, &[TAB, ENTER]);
    }

    fn may_see(&mut self, at: usize, see: Choice) {
        let choice = RemoteChoice::new(see, Choice::Never);
        let now = self.clock(at);
        let request = DevicesRequest::AllowRemote(choice);
        let effects = self.all[at].center.chat(request, now);
        self.follow(at, effects);
        self.pass(1);
    }

    /// As in `together`, but the last one asks its person each time.
    fn that_ask() -> Home {
        let mut home = Home::together(2);
        home.may_see(1, Choice::Ask);
        home
    }

    #[track_caller]
    fn assert_no_bar(&mut self, at: usize) {
        assert!(!self.sees(at).contains("sees this screen"));
        assert!(!self.is_shared(at));
    }
}

#[test]
fn from_the_click_to_the_picture_and_back() {
    let mut home = Home::together(2);
    home.look_in(0, 3, 1);
    home.assert_sees(1, &format!("{FIRST} sees this screen."));

    // Whatever happens there is here as well: a view, letters, a dialog.
    home.press(1, &[ESCAPE, ESCAPE]);
    home.assert_same_picture(0, 1);
    home.write(1, "hello");
    home.assert_same_picture(0, 1);
    home.press(1, &[BACK, BACK]);
    home.assert_same_picture(0, 1);
    // Longer than each side waits for a sign of life.
    home.pass(60);
    home.assert_same_picture(0, 1);

    // The same keys as those that stop it there lead back here.
    assert!(!home.stop_with_keys(0), "nobody sees this screen");
    home.pass(1);
    home.assert_logged(0, "remote: over: Closed");
    home.assert_logged(1, "remote: over: Closed");
    home.assert_no_bar(1);
    home.assert_quiet(0);
    home.assert_quiet(1);
    home.assert_sees(0, "All parts work.");
}

#[test]
fn the_visit_is_in_the_unit_there() {
    let mut home = Home::together(2);
    home.all[1].center.set_time(1_800_000_000_000);
    home.look_in(0, 3, 1);
    home.pass(120);
    home.stop_with_keys(0);
    home.press(1, &[ESCAPE, ESCAPE]);
    home.write(1, "show unit\n");
    home.assert_sees(1, "Who was here");
    home.assert_sees(1, "2 minutes");
}

/// Enter alone says no, because it can be meant for something else.
#[test]
fn a_person_there_is_asked_and_says_no_and_then_yes() {
    let mut home = Home::that_ask();
    home.open_page(0, 3);
    for (keys, answer) in [(&[ENTER][..], "No"), (&[TAB, ENTER][..], "Yes")] {
        if answer == "No" {
            home.see(0);
        } else {
            home.connect_again(0);
        }
        home.assert_sees(0, "Somebody at kitchen has to agree");
        home.assert_sees(
            1,
            &format!(
                "May {} see this screen?",
                "the EvolOS that started the unit"
            ),
        );
        home.assert_no_bar(1);
        home.press(1, keys);
        if answer == "No" {
            home.assert_sees(0, "Somebody at kitchen said no");
            home.assert_quiet(1);
        }
    }
    home.assert_logged(0, SEE);
    home.in_real_size(0);
    home.assert_same_picture(0, 1);
}

/// "Always means always": the next one can come at once.
#[test]
fn a_person_there_stops_it_and_the_manager_comes_back() {
    let mut home = Home::together(2);
    home.look_in(0, 3, 1);
    for _ in 0..3 {
        assert!(home.stop_with_keys(1));
        home.pass(1);
        home.assert_no_bar(1);
        home.assert_logged(1, "remote: over: StoppedThere");
        home.assert_sees(0, "Somebody at kitchen stopped it");
        home.assert_sees(0, "This is the last picture.");
        home.assert_sees(1, &format!("{FIRST} may come back at any time."));
        home.assert_quiet(1);
        home.connect_again(0);
        home.assert_logged(0, SEE);
        home.in_real_size(0);
        home.assert_same_picture(0, 1);
    }
}

/// The sign of the display lies above everything, so it must not lie above a button.
#[test]
fn the_sign_covers_no_button_of_a_view() {
    let mut home = Home::together(2);
    home.look_in(0, 3, 1);
    // The upper edge of the X and of the gear, both at the upper right.
    let corner = (SIZE.0 - 30, 16);
    home.press(1, &[ESCAPE]);
    for expected in [View::Chat, View::Setup, View::Chat] {
        assert!(!home.click(1, corner), "nobody wanted to stop it");
        assert_eq!(home.all[1].app.view, expected);
        assert!(home.is_shared(1));
    }
    let (width, height) = SIZE;
    let tab = Sign { width, height }.tab();
    assert!(home.click(1, (tab.x + tab.width / 2, tab.y + tab.height / 2)));
    home.pass(1);
    home.assert_no_bar(1);
    home.assert_sees(0, "Somebody at kitchen stopped it");
}

/// Only the display and the manager of the cells still work there.
#[test]
fn a_stop_there_needs_neither_the_chat_nor_the_cell_that_sends() {
    let mut home = Home::together(2);
    home.look_in(0, 3, 1);
    home.all[1].hangs = true;
    home.all[1].remote_hangs = true;
    assert!(home.stop_with_keys(1));
    assert!(!home.is_shared(1));
    home.pass(3);
    home.assert_quiet(1);
    home.assert_sees(0, "Somebody at kitchen stopped it");
    // The chat does nothing there, and its last picture can still be seen.
    home.all[1].remote_hangs = false;
    home.connect_again(0);
    home.in_real_size(0);
    home.assert_same_picture(0, 1);
}

#[test]
fn a_line_that_breaks_leaves_the_last_picture_and_a_way_back() {
    let mut home = Home::together(2);
    home.look_in(0, 3, 1);
    home.break_session(0);
    home.pass(3);
    home.assert_sees(0, "The connection ended");
    home.assert_sees(0, "This is the last picture.");
    home.assert_no_bar(1);
    home.write(1, "x");
    assert!(!home.is_same_picture(0, 1), "nothing new comes any more");
    home.connect_again(0);
    home.in_real_size(0);
    home.assert_same_picture(0, 1);
}

/// Nobody hears of the break: the cable is out somewhere on the way.
#[test]
fn a_line_that_falls_silent_ends_on_both_sides_by_itself() {
    let mut home = Home::together(2);
    home.look_in(0, 3, 1);
    home.is_cut = true;
    home.pass(7);
    home.assert_sees(0, YOU_SEE_IT);
    home.pass(10);
    home.assert_sees(0, "The connection ended");
    home.assert_no_bar(1);
    home.assert_quiet(1);
    home.is_cut = false;
    home.pass(90);
    home.connect_again(0);
    home.in_real_size(0);
    home.assert_same_picture(0, 1);
}

#[test]
fn whoever_falls_over_leaves_nothing_behind() {
    for (at, side) in [(0, Looker), (1, Shown)] {
        let mut home = Home::together(2);
        home.look_in(0, 3, 1);
        home.crash(at, side);
        home.pass(3);
        home.assert_sees(0, "Something did not work, so the connection ended");
        home.assert_no_bar(1);
        home.assert_quiet(1);
        home.connect_again(0);
        home.in_real_size(0);
        home.assert_same_picture(0, 1);
    }
}

/// Also with nobody there: it starts by itself, and the choice is on its stick.
#[test]
fn a_restart_there_ends_it_and_then_it_can_be_seen_again() {
    let mut home = Home::together(2);
    home.look_in(0, 3, 1);
    home.switch_off(1);
    home.pass(5);
    home.assert_sees(0, "The connection ended");
    home.connect_again(0);
    home.assert_sees(0, "kitchen does not answer");
    home.switch_on(1);
    home.connect_again(0);
    home.in_real_size(0);
    home.assert_same_picture(0, 1);
}

#[test]
fn two_managers_want_the_same_computer() {
    let mut home = Home::together(3);
    // The attic sees the kitchen, and the first one comes as well.
    home.look_in(2, 2, 1);
    home.assert_sees(1, "attic sees this screen.");
    home.open_page(0, 4);
    home.see(0);
    home.assert_sees(0, "attic is connected there already");
    home.assert_same_picture(2, 1);

    home.connect_again(0);
    home.in_real_size(0);
    home.assert_same_picture(0, 1);
    home.assert_sees(1, &format!("{FIRST} sees this screen."));
    home.assert_sees(2, &format!("{FIRST} took over"));
    home.assert_quiet_looker(2);
    // And back again.
    home.connect_again(2);
    home.assert_sees(2, &format!("{FIRST} is connected there already"));
    home.connect_again(2);
    home.in_real_size(2);
    home.assert_same_picture(2, 1);
    home.assert_sees(0, "attic took over");
}

/// Both at the same time, each at another computer.
#[test]
fn whoever_is_seen_can_look_at_a_third_one() {
    let mut home = Home::together(3);
    home.look_in(0, 4, 1);
    // Over what others may do here, letting somebody in, and the attic.
    home.look_in(1, 2, 2);
    home.pass(1);
    // The first one sees the attic on the screen of the kitchen.
    home.assert_same_picture(0, 1);
    home.assert_same_picture(1, 2);
    home.write(2, "hello");
    home.assert_same_picture(1, 2);
    home.assert_same_picture(0, 1);

    // Nobody new gets in where somebody looks away, so there is no circle.
    home.break_session(0);
    home.pass(3);
    home.assert_sees(0, "The connection ended");
    home.assert_same_picture(1, 2);
    home.connect_again(0);
    home.assert_sees(0, "Somebody there looks at attic now");
    home.connect_again(0);
    home.in_real_size(0);
    home.assert_no_bar(2);
    home.assert_quiet(2);
    home.assert_same_picture(0, 1);
    home.assert_sees(1, "The connection is closed");
}

/// Every key of `tests/qemu/sees.py`, in the same order.
#[test]
fn the_keys_of_the_test_in_qemu_lead_through_it() {
    let mut home = Home::together(2);
    // From Cancel back to the answers for the screen, and then on to Save.
    home.press(1, &[BACK, ENTER, BACK, BACK, ENTER, TAB, TAB, TAB, ENTER]);
    home.assert_sees(1, "Operate this computer Ask here See this screen Ask here");
    home.open_page(0, 3);
    home.see(0);
    home.press(1, &[ENTER]);
    home.assert_logged(1, "remote: refused: No");
    home.connect_again(0);
    home.press(1, &[TAB, ENTER]);
    home.assert_logged(1, "remote: agreed to See");
    home.in_real_size(0);
    home.assert_same_picture(0, 1);
    home.press(1, &[ESCAPE, ESCAPE]);
    home.write(1, "show cells\n");
    home.assert_same_picture(0, 1);
    home.press(1, &[ESCAPE]);
    home.assert_same_picture(0, 1);

    assert!(home.stop_with_keys(1));
    home.pass(1);
    let before = home.sees(0);
    home.write(1, "x");
    home.press(1, &[(keys::BACKSPACE, false)]);
    assert_eq!(home.sees(0), before);

    home.write(1, "show unit\n");
    home.press(1, &[BACK, ENTER, BACK, ENTER, TAB, TAB, ENTER]);
    home.assert_sees(1, "Operate this computer Ask here See this screen Always");
    home.press(1, &[ESCAPE, ESCAPE]);
    home.connect_again(0);
    home.in_real_size(0);
    home.assert_same_picture(0, 1);

    // Two starts there, and the first one is without its chat.
    for hangs in [true, false] {
        home.switch_off(1);
        home.pass(1);
        home.assert_sees(0, "This is the last picture.");
        home.hangs_next = hangs;
        home.switch_on(1);
        home.connect_again(0);
        home.assert_logged(0, SEE);
        if hangs {
            assert!(home.stop_with_keys(1));
            home.assert_logged(1, "remote: over: StoppedThere");
        } else {
            home.pass(1);
            let all = home.sees(0);
            assert!(all.contains("You see this screen."), "{all}");
        }
    }
    assert!(!home.stop_with_keys(0), "it leads back");
    home.pass(1);
    home.assert_sees(0, "All parts work.");
}
