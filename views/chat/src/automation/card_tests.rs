//! What a person did before the card was on the screen, or on a card that is gone,
//! must switch nothing. And no other cell may take away the mouse.

use super::tests::*;
use super::*;
use crate::{
    app::{View, tests::*},
    turn::Turn,
};
use evolos_automation_view::Action as ThingChange;
use evolos_protocol::{
    AutomationRequest, FromManager, ROUND, Thing, ToManager, ViewKind, WindowEvent, keys,
};
use std::{
    format,
    time::{Duration, Instant},
    vec,
};

const NO: (u32, bool) = (5, false);
const YES: (u32, bool) = (5, true);

/// The card is open, but the last picture is still on the screen.
fn not_shown_yet() -> App {
    let mut app = at_home();
    app.change_thing(ThingChange::Switch(1, true));
    app.device(DevicesEvent::Question(Some(question(5, "heater", true))));
    app.tick(app.now);
    assert_eq!(app.question, Some(Question::Automation));
    app
}

fn wait(app: &mut App, milliseconds: u64) {
    app.tick(app.now + Duration::from_millis(milliseconds));
}

fn place_of(app: &App, action: Action) -> (i32, i32) {
    let hit = app.hits.iter().find(|hit| hit.1 == action);
    let area = hit.expect("shown").0;
    (area.x + area.width / 2, area.y + area.height / 2)
}

fn point(app: &mut App, (x, y): (i32, i32), pressed: bool) {
    let (x, y) = (x as u32, y as u32);
    app.window(WindowEvent::Pointer { x, y, pressed });
}

fn switched(app: &mut App) -> bool {
    let is_switch = |effect: &Effect| matches!(effect, Effect::Automation(_));
    app.take_effects().iter().any(is_switch)
}

#[test]
fn the_time_of_the_card_begins_when_a_person_can_see_it() {
    let mut app = not_shown_yet();
    app.window(WindowEvent::Shown);
    for _ in 0..3 {
        wait(&mut app, 5000);
        click(&mut app, Action::Agree);
        assert_eq!(answers(&mut app), [], "its picture is not there yet");
    }
    app.window(WindowEvent::Shown);
    wait(&mut app, 499);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), []);
    // The next pictures do not begin the time again.
    app.window(WindowEvent::Shown);
    wait(&mut app, 1);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), [YES]);
}

#[test]
fn a_new_screen_begins_the_time_again() {
    let mut app = asked();
    pass(&mut app, 5000);
    app.window(WindowEvent::Surface {
        width: 1280,
        height: 800,
    });
    app.window(WindowEvent::Shown);
    wait(&mut app, 5000);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), [], "nothing is on the new screen");
    app.window(WindowEvent::Shown);
    pass(&mut app, 500);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), [YES]);
}

#[test]
fn no_early_key_leads_to_the_button_that_agrees() {
    for key in [keys::TAB, keys::RIGHT, keys::LEFT] {
        for enter in [keys::ENTER, keys::KEYPAD_ENTER, keys::SPACE] {
            let mut app = asked();
            pass(&mut app, 400);
            press(&mut app, key);
            assert_eq!(app.focus, Some(Action::Cancel));
            pass(&mut app, 200);
            press(&mut app, enter);
            assert_eq!(answers(&mut app), [NO], "{key} and {enter}");
        }
    }
}

#[test]
fn nothing_agrees_early_whatever_had_the_focus() {
    let mut app = asked();
    app.focus = Some(Action::Agree);
    press(&mut app, keys::ENTER);
    app.act(Action::Agree);
    assert_eq!(app.question, Some(Question::Automation));
    assert_eq!(answers(&mut app), []);
}

/// Keys wait while the chat draws, so they are older than the moment in which it
/// hears of them.
#[test]
fn a_busy_chat_does_not_take_an_old_key_for_a_new_one() {
    let mut app = asked();
    app.set_late(Duration::from_secs(3));
    pass(&mut app, 3400);
    press(&mut app, keys::TAB);
    click(&mut app, Action::Agree);
    assert_eq!(answers(&mut app), []);
    app.set_late(Duration::ZERO);
    press(&mut app, keys::TAB);
    press(&mut app, keys::ENTER);
    assert_eq!(answers(&mut app), [YES]);
}

#[test]
fn a_click_that_began_before_the_card_does_not_agree() {
    // Where the card will have its button.
    let there = place_of(&asked(), Action::Agree);
    for is_open in [false, true] {
        let mut app = if is_open { not_shown_yet() } else { at_home() };
        if !is_open {
            app.change_thing(ThingChange::Switch(1, true));
        }
        point(&mut app, there, true);
        ask(&mut app, question(5, "heater", true));
        pass(&mut app, 2000);
        assert_eq!(app.question, Some(Question::Automation));
        point(&mut app, there, true);
        point(&mut app, there, false);
        assert_eq!(answers(&mut app), []);
        // The next click counts.
        click(&mut app, Action::Agree);
        assert_eq!(answers(&mut app), [YES]);
    }
}

/// Where the list has the switch of the heater.
fn switch_of_heater() -> (i32, i32) {
    let places = (0..1280).step_by(4);
    let mut places = places.flat_map(|x| (0..800).step_by(4).map(move |y| (x, y)));
    let mut app = at_home();
    let place = places.find(|&place| {
        point(&mut app, place, true);
        point(&mut app, place, false);
        app.take_effects().iter().any(|effect| {
            let Effect::Automation(AutomationRequest::Switch { thing, .. }) = effect else {
                return false;
            };
            *thing == id("heater")
        })
    });
    place.expect("a switch")
}

#[test]
fn a_click_on_the_list_ends_with_a_card() {
    let there = switch_of_heater();
    for is_up_on_card in [false, true] {
        let mut app = at_home();
        app.change_thing(ThingChange::Switch(2, true));
        app.take_effects();
        app.view();
        point(&mut app, there, true);
        ask(&mut app, question(5, "pump", true));
        assert_eq!(app.question, Some(Question::Automation));
        if is_up_on_card {
            point(&mut app, there, false);
        }
        app.device(DevicesEvent::Question(None));
        pass(&mut app, 10);
        point(&mut app, there, !is_up_on_card);
        point(&mut app, there, false);
        assert!(!switched(&mut app));
        point(&mut app, there, true);
        point(&mut app, there, false);
        assert!(switched(&mut app), "the next click counts");
    }
}

/// Escape closes each card, also while the button is down on it.
#[test]
fn a_click_on_any_card_does_nothing_below_it() {
    let there = switch_of_heater();
    for card in [Question::Power, Question::NewChat] {
        let mut app = at_home();
        app.question = Some(card);
        app.view();
        point(&mut app, there, true);
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.question, None);
        point(&mut app, there, true);
        point(&mut app, there, false);
        assert!(!switched(&mut app), "{card:?}");
        point(&mut app, there, true);
        point(&mut app, there, false);
        assert!(switched(&mut app), "the next click counts");
    }
}

/// Here the button goes up while the card is there, so the list hears of it late.
#[test]
fn a_click_that_ends_on_a_card_does_not_go_on_below_it() {
    let there = switch_of_heater();
    let mut app = at_home();
    point(&mut app, there, true);
    app.act(Action::Power);
    pass(&mut app, 0);
    point(&mut app, there, false);
    press(&mut app, keys::ESCAPE);
    point(&mut app, there, false);
    assert!(!switched(&mut app));
}

/// The card is gone, but its picture is still there. Whoever clicks means the card.
#[test]
fn a_click_on_an_old_picture_does_nothing() {
    let there = switch_of_heater();
    let mut app = at_home();
    app.act(Action::Power);
    app.view();
    app.act(Action::Cancel);
    for is_new in [false, true] {
        point(&mut app, there, true);
        point(&mut app, there, false);
        assert_eq!(switched(&mut app), is_new);
        app.view();
    }
}

/// The cell of a view hears that the button is up, even if it went up on a card.
#[test]
fn a_view_in_its_own_cell_does_not_wait_for_the_end_of_a_click() {
    const VIEW: &str = r#"{"title":"Counter","values":{"count":0},"content":[{"button":"Add","do":"count = count + 1"},{"text":"Now {count}"}]}"#;
    let mut app = started();
    exchange(
        &mut app,
        "I need a flibber",
        VIEW,
        evolos_protocol::End::Finished,
    );
    app.view();
    assert!(matches!(app.view, View::Made(_)));
    assert_eq!(app.open[0].content.kind, ViewKind::Made);
    let shows = |app: &mut App, text: &str| {
        let items = app.view();
        items.iter().any(|item| {
            matches!(&item.shape, evolos_elements::paint::Shape::Text { text: one, .. } if one.contains(text))
        })
    };
    let places = (0..1280).step_by(8);
    let there = places
        .flat_map(|x| (60..700).step_by(8).map(move |y| (x, y)))
        .find(|&place| {
            point(&mut app, place, true);
            point(&mut app, place, false);
            shows(&mut app, "Now 1")
        });
    let there = there.expect("the button");
    point(&mut app, there, true);
    app.view();
    app.act(Action::Power);
    app.tick(app.now);
    app.view();
    point(&mut app, there, false);
    press(&mut app, keys::ESCAPE);
    point(&mut app, there, false);
    assert!(shows(&mut app, "Now 1"), "the click went on below the card");
    point(&mut app, there, true);
    point(&mut app, there, false);
    assert!(shows(&mut app, "Now 2"), "the next click counts");
}

/// A cell that never stops sends one thing after the other.
fn flood(number: usize) -> AutomationEvent {
    let room = format!("room {}", number % 97);
    AutomationEvent::Thing(Thing {
        about: format!("text {number}"),
        room: Some(room),
        ..thing(&format!("thing {}", number % 3000))
    })
}

/// As the main program does it, with a cell that always has more to say.
struct Flooded {
    app: App,
    start: Instant,
    sent: usize,
    effects: Vec<Effect>,
}

impl Flooded {
    fn round(&mut self, event: Option<WindowEvent>) {
        self.app
            .tick(Duration::from_secs(100) + self.start.elapsed());
        event.into_iter().for_each(|event| self.app.window(event));
        let (start, before) = (Instant::now(), self.sent);
        let mut turn = Turn::begin(start.elapsed());
        while turn.goes_on(start.elapsed()) {
            self.app.automation(flood(self.sent));
            self.sent += 1;
        }
        assert!((1..=ROUND).contains(&(self.sent - before)));
        self.effects.extend(self.app.take_effects());
        self.app.view();
        self.app.window(WindowEvent::Shown);
    }

    fn click(&mut self, action: Action) {
        let (x, y) = place_of(&self.app, action);
        for pressed in [false, true, false] {
            let (x, y) = (x as u32, y as u32);
            self.round(Some(WindowEvent::Pointer { x, y, pressed }));
        }
    }
}

#[test]
fn a_flooding_automation_can_be_ended_from_the_chat() {
    let mut app = at_home();
    let cell = evolos_protocol::CellInfo {
        name: "automate".into(),
        state: evolos_protocol::CellState::Running,
        restarts: 0,
        rights: "none".into(),
        talks_to: "devices, chat".into(),
    };
    app.manager(FromManager::Cell { index: 3, cell });
    app.view();
    let mut flooded = Flooded {
        app,
        start: Instant::now(),
        sent: 0,
        effects: vec![],
    };
    // The list is open while it grows.
    (0..100).for_each(|_| flooded.round(None));
    // The first Escape leads to the net, the second one to the chat.
    for _ in 0..2 {
        assert_eq!(flooded.app.view, View::Automation);
        flooded.round(Some(WindowEvent::Key(evolos_protocol::Key {
            usage: keys::ESCAPE,
            ..Default::default()
        })));
    }
    assert_eq!(flooded.app.view, View::Chat);
    flooded.click(Action::ToggleCells);
    flooded.click(Action::SelectCell(3));
    flooded.click(Action::EndCell(3));
    let end = Effect::Manager(ToManager::EndCell(3));
    assert!(flooded.effects.contains(&end), "{:?}", flooded.effects);
    flooded.app.automation_lost();
    assert!(!flooded.app.automation.is_waiting());
}

/// The wish of a person ends after a while, also if nothing else wakes the chat.
#[test]
fn the_chat_wakes_while_a_wish_waits() {
    let mut app = at_home();
    app.change_thing(ThingChange::Switch(1, true));
    let effects = app.take_effects();
    let is_wish = |it: &Effect| matches!(it, Effect::Automation(AutomationRequest::Switch { .. }));
    assert!(effects.iter().any(is_wish));
    app.show(View::Chat);
    assert!(
        app.rest()
            .is_some_and(|rest| rest <= Duration::from_secs(30))
    );
}
