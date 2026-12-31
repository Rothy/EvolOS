//! A person uses mouse and keyboard of another computer, with nobody there: from the
//! mouse here to the button there, and back to the picture. A click counts only for what
//! the person saw.

mod arriving;

use super::{screens::SIZE, *};
use crate::{
    app::{Action, Question, View},
    automation::alert_tests::freezer,
    music::tests::play_music,
    unlock::Unlock,
};
use evolos_actions::Layout;
use evolos_automation_view::{Action as ThingChange, net::Step};
use evolos_elements::paint::{Rect, Shape};
use evolos_player_view::Action as Change;
use evolos_protocol::{
    AutomationEvent, Choice, Contact, DevicesEvent, DevicesState, KeysEvent, KeysRequest,
    KeysState, Plugged, PluggedState, RemoteChoice, RemoteQuestion, RemoteWish, Safety, Watched,
    WifiEvent, WifiNetwork, WifiRequest, WifiState,
};
use evolos_setup::{Effect as Request, Marked};

const OPERATE: &str = "remote: Operate was accepted";
const FIRST: &str = "The EvolOS that started the unit";
const NO_KEY: &str = "A key did not count. Please click where to go on. Until then, nothing \
                      you type arrives.";
const CLICK_AGAIN: &str = "Your last click did not count. Please click again. Until then, nothing \
                           you type arrives.";
const CLICK_SOMEWHERE: &str = "Please click where to go on. Until then, nothing you type arrives.";
/// The gear at the upper right corner, which opens Setup, and closes it as an X.
const GEAR: (u32, u32) = (SIZE.0 - 30, 16);
const CONTROL_ESCAPE: Key = Key {
    usage: keys::ESCAPE,
    shift: false,
    control: true,
    alt: false,
    alt_graph: false,
    caps_lock: false,
};

type Place = (u32, u32);

impl Home {
    /// On the page of the other computer, whose first button it is.
    fn operate(&mut self, at: usize) {
        self.assert_sees(at, "Operate");
        self.press(at, &[TAB, ENTER]);
        self.assert_logged(at, OPERATE);
        self.pass(1);
    }

    /// The first one operates the kitchen, which shows an empty chat.
    fn operated(count: usize) -> Home {
        let mut home = Home::together(count);
        home.open_page(0, count + 1);
        home.operate(0);
        home.assert_logged(1, "remote: begins: Operate");
        home.press(0, &[ESCAPE, ESCAPE]);
        assert_eq!(home.all[1].app.view, View::Chat);
        home
    }

    /// Where this text is on the screen there.
    #[track_caller]
    fn place_of(&mut self, at: usize, text: &str) -> Place {
        let items = self.all[at].app.view().into_iter();
        let mut places = items.filter_map(|item| match item.shape {
            Shape::Text {
                x,
                baseline,
                text: one,
                ..
            } if one.trim() == text => Some((x as u32 + 4, baseline as u32 - 4)),
            _ => None,
        });
        // A card is drawn last.
        let place = places.by_ref().last();
        place.unwrap_or_else(|| panic!("{text:?} is not there"))
    }

    /// With the mouse here, at this point of the screen there.
    fn hold(&mut self, at: usize, there: Place) {
        let place = self.in_view(at, there);
        self.point(at, place, false);
        self.point(at, place, true);
    }

    fn release(&mut self, at: usize, there: Place) {
        let place = self.in_view(at, there);
        self.point(at, place, false);
    }

    fn click_there(&mut self, at: usize, there: Place) {
        self.hold(at, there);
        self.release(at, there);
        self.pass(1);
    }

    fn key(&mut self, at: usize, key: Key) {
        let app = &mut self.all[at].app;
        app.view();
        app.window(WindowEvent::Key(key));
        self.settle();
        self.pass(1);
    }

    /// Without a moment for the picture.
    fn press_at_once(&mut self, at: usize, (usage, shift): (u8, bool)) {
        let app = &mut self.all[at].app;
        app.view();
        app.window(WindowEvent::Key(Key {
            usage,
            shift,
            ..Key::default()
        }));
        self.settle();
    }

    fn may(&mut self, at: usize, choice: Choice) {
        let now = self.clock(at);
        let request = DevicesRequest::AllowRemote(RemoteChoice::new(choice, choice));
        let effects = self.all[at].center.chat(request, now);
        self.follow(at, effects);
        self.pass(1);
    }

    /// The networks that Setup there wanted to join since the last time.
    fn joined(&mut self, at: usize) -> Vec<String> {
        let asked = self.all[at].asked.drain(..);
        let names = asked.filter_map(|request| match request {
            Request::Wifi(WifiRequest::Join { name, .. }) => Some(name),
            _ => None,
        });
        names.collect()
    }

    /// A form there has the fields for a name, a Wi-Fi and its password, and the first one
    /// is chosen.
    fn with_form(&mut self, at: usize) {
        let app = &mut self.all[at].app;
        app.device(DevicesEvent::Plugged(Plugged {
            port: 3,
            name: "A board".into(),
            state: PluggedState::Embedded {
                name: String::new(),
                chip: "ESP32-C3".into(),
                firmware: "0.6.0".into(),
                id: [2; 6],
            },
        }));
        self.write(0, "show devices\n");
        let pair = self.place_of(at, "Pair");
        self.click_there(0, pair);
    }

    /// Less than a second, so not everything has settled.
    fn pass_ms(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.turn();
    }

    /// So often, a moment apart. Each one arrives right before the next one, so the person
    /// has not seen yet what came of it.
    fn do_again(&mut self, count: usize, act: impl Fn(&mut Home)) {
        for _ in 0..count {
            self.arrive();
            self.be_late(0);
            act(self);
            self.pass_ms(180);
        }
        self.arrive();
        self.pass(1);
    }

    /// The person writes a name, and the Tab after it is refused.
    fn with_refused_tab(&mut self) {
        self.with_form(1);
        self.write(0, "anna");
        self.pass(2);
        self.be_late(0);
        self.press_at_once(0, TAB);
        self.with_alert(1);
    }

    /// All fields of that form, one after another.
    #[track_caller]
    fn assert_form(&mut self, at: usize, name: &str, network: &str) {
        let or = |text: &str, hint: &str| String::from(if text.is_empty() { hint } else { text });
        let name = or(name, "For example: Balcony");
        let network = or(network, "Empty to keep the one it has");
        // Nothing is in the last one.
        let all =
            format!("Name {name} Your Wi-Fi {network} Password of the Wi-Fi The device keeps it");
        self.assert_sees(at, &all);
    }

    /// Without a moment for the picture or for an answer.
    fn write_at_once(&mut self, at: usize, text: &str) {
        write(&mut self.all[at].app, text);
        self.settle();
    }

    /// Another computer wants to see this one, or does not any more.
    fn ask_there(&mut self, at: usize, asks: bool) {
        let question = asks.then(|| RemoteQuestion {
            number: 7,
            from: "Study".into(),
            wish: RemoteWish::Session(What::See),
            seconds: Some(60),
        });
        let event = DevicesEvent::RemoteQuestion(question);
        let app = &mut self.all[at].app;
        app.device(event);
        app.tick(app.now);
    }

    /// The freezer there gets warm.
    fn with_alert(&mut self, at: usize) {
        let app = &mut self.all[at].app;
        app.automation_connected();
        app.automation(AutomationEvent::Devices(DevicesState::Active));
        let since = Duration::ZERO;
        app.automation(freezer(Watched::Alert { since }));
    }

    /// Setup there has these networks in its list, and is open.
    fn with_wifi(&mut self, at: usize, names: &[&str]) {
        let networks = names.iter().map(|name| WifiNetwork {
            name: (*name).into(),
            signal: -50,
            safety: Safety::Wpa2,
            known: true,
        });
        self.all[at].app.wifi(WifiEvent::Networks {
            networks: networks.collect(),
            last: true,
        });
    }
}

#[test]
fn a_click_and_letters_do_there_what_they_do_here() {
    let mut home = Home::operated(2);
    home.assert_sees(0, "You operate kitchen. Control + Escape leads back.");
    home.assert_sees(1, &format!("{FIRST} operates this computer."));
    let own = home.all[0].app.view;

    for expected in [View::Setup, View::Chat, View::Setup, View::Chat] {
        home.click_there(0, GEAR);
        assert_eq!(home.all[1].app.view, expected);
        assert_eq!(home.all[0].app.view, own);
    }
    home.write(0, "hello there");
    assert_eq!(home.all[1].app.editor.text(), "hello there");
    assert_eq!(home.all[0].app.editor.text(), "");
    // Nothing of it was a hand there, and the person reads of no trouble.
    home.assert_sees(0, "You operate kitchen.");

    home.key(0, CONTROL_ESCAPE);
    home.assert_logged(0, "remote: over: Closed");
    home.assert_logged(1, "remote: over: Closed");
    home.assert_quiet(0);
    home.assert_quiet(1);
    home.assert_sees(0, "All parts work.");
    assert_eq!(home.all[1].app.editor.text(), "hello there");
}

/// The button goes down at one place and up at another one, and longer than anybody waits
/// for a sign of life.
#[test]
fn a_drag_moves_a_slider_there() {
    let mut home = Home::operated(2);
    let kitchen = &mut home.all[1].app;
    play_music(kitchen);
    kitchen.act(Action::OpenMusic);
    kitchen.view();
    let hits = kitchen.player.hits().iter();
    let mut sliders = hits.filter(|(_, action)| *action == Change::Volume);
    let slider = sliders.next().expect("a slider").0;
    let y = (slider.y + slider.height / 2) as u32;
    let x = |percent: i32| (slider.x + slider.width * percent / 100) as u32;
    home.pass(1);
    let volume = |home: &Home| {
        home.all[1]
            .app
            .setup
            .loudness()
            .map(|(_, volume, _)| volume)
    };

    home.hold(0, (x(20), y));
    home.pass(3);
    let first = volume(&home);
    assert!(first < Some(50), "{first:?}");
    let mut last = first;
    for percent in [40, 60, 80] {
        let place = home.in_view(0, (x(percent), y));
        home.point(0, place, true);
        home.pass(3);
        let now = volume(&home);
        assert!(now > last, "{now:?} after {last:?}");
        last = now;
    }
    home.release(0, (x(80), y));
    home.pass(1);
    assert_eq!(volume(&home), last, "the end of it chooses nothing");
    assert_eq!(home.all[1].app.view, View::Music);
}

/// It moves what is below the pointer there.
#[test]
fn the_wheel_moves_a_list_there() {
    let mut home = Home::operated(2);
    let kitchen = &mut home.all[1].app;
    kitchen.automation_connected();
    kitchen.automation(AutomationEvent::Devices(DevicesState::Active));
    for number in 1..9 {
        let AutomationEvent::Sensor(mut sensor) = freezer(Watched::Well) else {
            panic!("a sensor");
        };
        sensor.id.owner = [number; 16];
        sensor.from = format!("Board {number}");
        kitchen.automation(AutomationEvent::Sensor(sensor));
    }
    home.write(0, "show automation\n");
    // The page with everything that is there, room by room.
    let things = ThingChange::Net(Step::Things);
    home.all[1].app.change_thing(things);
    home.pass(1);
    let picture = |home: &mut Home| {
        home.draw(1);
        home.picture(1).pixels.clone()
    };
    let before = picture(&mut home);
    home.release(0, (SIZE.0 / 2, SIZE.1 / 2));
    home.wheel(0, -5);
    home.pass(1);
    assert!(picture(&mut home) != before);
    home.wheel(0, 5);
    home.pass(1);
    assert!(picture(&mut home) == before, "and back");
}

/// Each person gets what is printed on their own keys.
#[test]
fn letters_are_those_of_the_keyboard_here() {
    const A: u8 = keys::A;
    let german = [
        (A + 25, false), // y
        (A + 4, false),
        (A + 18, false),
        (A + 16, true),  // @
        (A + 24, false), // z
    ];
    for (layout, expected) in [(Layout::German, "yes@z"), (Layout::Us, "zesqy")] {
        let mut home = Home::together(2);
        home.all[0].app.setup.layout = layout;
        home.open_page(0, 3);
        home.operate(0);
        home.press(0, &[ESCAPE, ESCAPE]);
        for (usage, alt_graph) in german {
            let key = Key {
                usage,
                alt_graph,
                ..Key::default()
            };
            home.key(0, key);
        }
        assert_eq!(home.all[1].app.editor.text(), expected);
        // The keyboard there keeps its own.
        home.press(0, &[(keys::BACKSPACE, false)].repeat(5));
        home.pass(3);
        home.write(1, "yz");
        assert_eq!(home.all[1].app.editor.text(), "yz");
    }
}

#[test]
fn tab_and_escape_belong_to_the_other_computer() {
    let mut home = Home::operated(2);
    let own = home.all[0].app.view;
    home.write(0, "restart\n");
    assert_eq!(home.all[1].app.question, Some(Question::Power));
    let before = home.all[1].app.focus;
    home.press(0, &[TAB]);
    assert_ne!(home.all[1].app.focus, before, "Tab arrives");
    home.press(0, &[BACK]);
    assert_eq!(home.all[1].app.focus, before);
    home.press(0, &[ESCAPE]);
    assert_eq!(home.all[1].app.question, None, "and so does Escape");
    assert_eq!(home.all[0].app.view, own);
    assert_eq!(home.all[1].restarts, 0);

    // These two together stay here, and that computer never hears of them.
    home.write(0, "restart\n");
    home.key(0, CONTROL_ESCAPE);
    assert_ne!(home.all[0].app.view, own);
    assert_eq!(home.all[1].app.question, Some(Question::Power));
}

/// Another manager wants to take over, and somebody there would have to agree.
#[test]
fn a_card_that_opens_while_the_click_is_on_its_way_is_not_answered() {
    let mut home = Home::together(3);
    home.may(1, Choice::Ask);
    home.open_page(0, 4);
    home.press(0, &[TAB, ENTER]);
    home.assert_sees(1, "operate this computer?");
    // Somebody there agrees once.
    home.press(1, &[TAB, ENTER]);
    home.assert_logged(0, OPERATE);
    home.pass(3);
    home.press(0, &[ESCAPE, ESCAPE]);
    home.open_page(2, 2);
    home.press(2, &[TAB, ENTER]);
    home.assert_sees(2, &format!("{FIRST} is connected there already"));

    // Where the answers of the card are, by one that was there before.
    home.press(2, &[TAB, ENTER]);
    home.pass(1);
    let yes = home.place_of(1, "Yes, this time");
    let no = home.place_of(1, "No");
    home.press(0, &[ESCAPE]);
    home.assert_logged(1, "remote: refused: No");
    assert_eq!(home.all[1].app.question, None);

    for (place, text) in [(no, "No"), (yes, "Yes, this time")] {
        home.press(2, &[TAB, ENTER]);
        home.assert_sees(2, &format!("{FIRST} is connected there already"));
        // The person here still sees the chat there.
        home.be_late(0);
        home.hold(0, place);
        home.release(0, place);
        home.press(2, &[TAB, ENTER]);
        home.arrive();
        home.pass(1);
        home.assert_sees(1, "May attic operate this computer?");
        assert_eq!(home.all[1].app.question, Some(Question::Remote), "{text}");
        home.assert_sees(0, CLICK_AGAIN);
        if text == "No" {
            // Now the person has seen it. No is always possible.
            home.click_there(0, place);
            home.assert_logged(1, "remote: refused: No");
            home.assert_sees(0, "You operate kitchen.");
        }
    }
    // The same yes on purpose. Somebody has to sit there for it.
    home.click_there(0, yes);
    assert_eq!(home.all[1].app.question, Some(Question::Remote));
    home.assert_sees(
        1,
        "Only somebody who sits at this computer can agree to this.",
    );
    home.assert_sees(0, "You operate kitchen.");
    // Enter is no way around it.
    home.press(0, &[ENTER]);
    assert_eq!(home.all[1].app.question, Some(Question::Remote));
}

/// The strongest network is always at the top.
#[test]
fn a_list_that_moves_below_the_pointer_gives_nothing_else() {
    let mut home = Home::operated(2);
    let state = WifiState::Idle;
    let looking = false;
    home.all[1].app.wifi(WifiEvent::State { state, looking });
    home.with_wifi(1, &["Harbour", "Lighthouse"]);
    home.write(0, "wifi\n");
    assert_eq!(home.all[1].app.view, View::Setup);
    let harbour = home.place_of(1, "Harbour");

    // The list turns around while the click is on its way.
    home.be_late(0);
    home.hold(0, harbour);
    home.release(0, harbour);
    home.with_wifi(1, &["Lighthouse", "Harbour"]);
    home.pass(1);
    home.arrive();
    home.pass(1);
    assert_eq!(home.joined(1), [""; 0]);
    home.assert_sees(0, CLICK_AGAIN);

    // Something else on the screen moves, and the button is still the same one.
    home.be_late(0);
    let harbour = home.place_of(1, "Harbour");
    home.hold(0, harbour);
    home.release(0, harbour);
    home.with_wifi(1, &["Lighthouse", "Harbour", "Office"]);
    home.pass(1);
    home.arrive();
    home.pass(1);
    assert_eq!(home.joined(1), ["Harbour"]);
    home.assert_sees(0, "You operate kitchen.");
}

/// Their mouse and keyboard always go first.
#[test]
fn a_hand_there_in_the_middle_of_a_click_ends_it() {
    let mut home = Home::operated(2);
    home.hold(0, GEAR);
    home.real_key(1, keys::A + 7);
    home.pass(1);
    let wait = "Somebody at kitchen is using it. Your mouse and keyboard wait.";
    home.assert_sees(0, wait);
    home.release(0, GEAR);
    home.pass(3);
    assert_eq!(home.all[1].app.view, View::Chat, "nothing is pressed");
    assert_eq!(home.all[1].app.editor.text(), "h");
    // Whoever is there may have chosen something else, so letters wait for a click.
    home.assert_sees(0, CLICK_SOMEWHERE);
    home.write(0, "x");
    assert_eq!(home.all[1].app.editor.text(), "h");
    let (x, y) = home.place_of(1, "h");
    home.click_there(0, (x + 40, y));
    home.assert_sees(0, "You operate kitchen.");
    home.write(0, "i");
    assert_eq!(home.all[1].app.editor.text(), "hi");

    // The other one clicks while the button here is down: that is theirs alone.
    let new = GEAR;
    home.hold(0, (400, 300));
    assert!(!home.click(1, new));
    assert_eq!(home.all[1].app.view, View::Setup);
    home.write(0, "x");
    home.release(0, (400, 300));
    home.pass(3);
    assert_eq!(home.all[1].app.view, View::Setup);
    home.click_there(0, GEAR);
    assert_eq!(home.all[1].app.view, View::Chat, "and then it works again");
}

#[test]
fn a_line_that_breaks_with_the_button_down_presses_nothing() {
    for is_silent in [false, true] {
        let mut home = Home::operated(2);
        home.write(0, "restart\n");
        let restart = home.place_of(1, "Restart");
        home.hold(0, restart);
        home.pass(3);
        if is_silent {
            home.is_cut = true;
        } else {
            home.break_session(0);
        }
        home.release(0, restart);
        home.pass(20);
        home.is_cut = false;
        home.assert_sees(0, "The connection ended");
        home.assert_quiet(1);
        assert_eq!(home.all[1].app.question, Some(Question::Power));
        assert_eq!(home.all[1].restarts, 0);

        // The person comes back and does it, still with nobody there.
        home.pass(90);
        home.press(0, &[TAB, ENTER]);
        home.assert_logged(0, OPERATE);
        home.pass(1);
        home.click_there(0, restart);
        assert_eq!(home.all[1].restarts, 1);
    }
}

/// Nobody is there to join a Wi-Fi again, so its password is kept for one start.
#[test]
fn a_restart_by_a_click_from_far_away_comes_back() {
    let mut home = Home::operated(2);
    home.write(0, "restart\n");
    let restart = home.place_of(1, "Restart");
    home.click_there(0, restart);
    assert_eq!(home.all[1].restarts_from_afar, 1);
    home.switch_off(1);
    home.pass(5);
    home.assert_sees(0, "The connection ended");
    home.switch_on(1);
    home.press(0, &[TAB, ENTER]);
    home.assert_logged(0, OPERATE);
    home.pass(1);
    home.write(0, "hello");
    assert_eq!(home.all[1].app.editor.text(), "hello");
}

/// It comes before everything else after a start, and nobody is there.
#[test]
fn the_passphrase_can_be_given_from_far_away() {
    let mut home = Home::together(2);
    home.open_page(0, 3);
    home.switch_off(1);
    home.switch_on(1);
    let app = &mut home.all[1].app;
    app.unlock = Unlock::waiting();
    app.setup.keys(KeysEvent::State(KeysState::Locked));
    home.pass(12);
    home.operate(0);
    home.write(0, "open it\n");
    let mut asked = home.all[1].asked.drain(..);
    let is_open =
        |request| matches!(request, Request::Keys(KeysRequest::Open(text)) if text == "open it");
    assert!(asked.any(is_open));
    drop(asked);
    let app = &mut home.all[1].app;
    app.setup.keys(KeysEvent::State(KeysState::Open));
    home.pass(1);
    assert!(!home.all[1].app.unlock.is_open());
    home.write(0, "hello");
    assert_eq!(home.all[1].app.editor.text(), "hello");
}

/// The mouse here is that of the third one, through the screen of the second one.
#[test]
fn from_the_operated_computer_a_third_one_can_be_operated() {
    let mut home = Home::operated(3);
    home.write(0, "show unit\n");
    // Over what others may do here, letting somebody in, and the attic.
    home.press(0, &[BACK, BACK, ENTER]);
    home.assert_logged(
        1,
        "remote: another computer has version 0.6.0, failed cells: 0",
    );
    home.press(0, &[TAB, ENTER]);
    home.assert_logged(1, OPERATE);
    home.assert_logged(2, "remote: begins: Operate");
    home.pass(1);
    home.assert_sees(1, "You operate attic. The arrow leads back.");
    home.press(0, &[ESCAPE, ESCAPE]);
    home.write(0, "hello");
    assert_eq!(home.all[2].app.editor.text(), "hello");
    assert_eq!(home.all[1].app.editor.text(), "");
    for expected in [View::Setup, View::Chat] {
        let there = home.in_view(1, GEAR);
        home.click_there(0, there);
        assert_eq!(home.all[2].app.view, expected);
    }
    // A button that is down in the third one goes up with the first line that breaks.
    let there = home.in_view(1, GEAR);
    home.hold(0, there);
    home.break_session(0);
    home.release(0, there);
    home.pass(3);
    assert_eq!(home.all[2].app.view, View::Chat);
    home.assert_sees(0, "The connection ended");

    // An empty computer that still shows a third one can be reached again.
    home.press(0, &[TAB, ENTER]);
    home.assert_sees(0, "Somebody there looks at attic now");
    home.press(0, &[TAB, ENTER]);
    home.pass(1);
    home.assert_quiet(2);
    home.write(0, "x");
    home.assert_sees(0, "You operate kitchen.");
}

/// A chat that hangs answers nothing, so clicks for it do not pile up.
#[test]
fn a_chat_that_hangs_looks_like_a_slow_connection() {
    let mut home = Home::operated(2);
    home.all[1].hangs = true;
    home.click_there(0, GEAR);
    home.pass(1);
    let slow = "The connection is slow. Your last click or key has not arrived yet.";
    home.assert_sees(0, slow);
    for _ in 0..10 {
        home.click_there(0, GEAR);
    }
    assert!(
        home.all[0].app.is_afar(),
        "and nothing happens here instead"
    );
    home.key(0, CONTROL_ESCAPE);
    home.assert_quiet(0);
    home.assert_quiet(1);
    // Its page is there, and a restart needs no chat.
    home.pass(12);
    // The button to operate it is still selected.
    home.press(0, &[TAB, TAB, TAB, ENTER]);
    home.assert_logged(0, "remote: Restart was accepted");
    home.pass(6);
    assert_eq!(home.all[1].restarts, 1);
}

/// As in `tests/qemu/operates.py`.
const PINK: u32 = 0xF2_879B;
const AMBER: u32 = 0xF2_C14E;
const RAISED: u32 = 0x18_302D;
const TEXT: u32 = 0xE9_F1EC;
/// So many points beside each other, four apart.
const WIDE: usize = 8;
const HIGH: i32 = 6;

impl Home {
    fn color(&mut self, at: usize, (x, y): (i32, i32)) -> u32 {
        let picture = self.picture(at);
        picture.pixels[(y * picture.width + x) as usize]
    }

    /// Left, top, right and bottom of the button that agrees, in a card in the middle. It
    /// is as bright as text while the pointer is above it, but no letter is as wide,
    /// and the line around the selected button is not as high.
    fn pink_button(&mut self, at: usize) -> Option<(u32, u32, u32, u32)> {
        self.draw(at);
        let (x, y) = (SIZE.0 / 2, SIZE.1 / 2);
        let mut found = Vec::new();
        for y in y - 150..y + 150 {
            let row = (x - 220..x + 220).step_by(4).collect::<Vec<_>>();
            let mut color = |x: u32| self.color(at, (x as i32, y as i32));
            let colors = row.iter().map(|x| color(*x)).collect::<Vec<_>>();
            for (places, colors) in row.windows(WIDE).zip(colors.windows(WIDE)) {
                let first = colors[0];
                let is_wide = colors.iter().all(|one| *one == first);
                let below = (places[WIDE / 2] as i32, y as i32 + HIGH);
                if [PINK, TEXT].contains(&first) && is_wide && self.color(at, below) == first {
                    found.push((places[0], y, places[WIDE - 1]));
                }
            }
        }
        Some((
            found.iter().map(|one| one.0).min()?,
            found.iter().map(|one| one.1).min()?,
            found.iter().map(|one| one.2).max()?,
            found.iter().map(|one| one.1).max()?,
        ))
    }

    /// Whether the unit there has a connection to another computer.
    fn is_connected(&self, at: usize) -> bool {
        let unit = self.all[at].app.devices.unit().expect("a unit");
        let mut others = unit.managers.iter().filter(|one| !one.is_me);
        others.any(|one| one.contact == Contact::Connected)
    }

    fn shows_setup(&mut self, at: usize) -> bool {
        self.draw(at);
        self.color(at, (SIZE.0 as i32 / 2, 8)) == RAISED
    }

    /// Whether the header says that something is wrong.
    fn warns(&mut self, at: usize) -> bool {
        self.draw(at);
        let mut header = (0..56).flat_map(|y| (0..SIZE.0 as i32).map(move |x| (x, y)));
        header.any(|place| self.color(at, place) == AMBER)
    }

    /// Where the button to shut down is in the card that opens there.
    fn ask_for_power(&mut self) -> Place {
        self.write(0, "restart\n");
        let (left, top, right, bottom) = self.pink_button(1).expect("the card there");
        (u32::midpoint(left, right), u32::midpoint(top, bottom))
    }
}

/// Every key and every click of `tests/qemu/operates.py`, in the same order. The place of a
/// button there comes from the picture as well.
#[test]
fn the_keys_of_the_test_in_qemu_lead_through_it() {
    let written = |home: &Home| home.all[1].app.editor.text();
    let mut home = Home::together(2);
    home.open_page(0, 3);
    home.operate(0);
    // The part of the screen that `in_view` in the test takes for the view.
    let area = home.all[0].app.open.last().expect("a view").content.area;
    let (width, height) = (SIZE.0 as i32, SIZE.1 as i32);
    assert_eq!(area, Rect::new(0, 56, width, height - 2 * 56));
    home.press(0, &[ESCAPE, ESCAPE]);
    assert_eq!(home.all[1].app.view, View::Chat);

    assert!(!home.shows_setup(1));
    home.click_there(0, GEAR);
    assert!(home.shows_setup(1));
    home.press(0, &[ESCAPE]);
    assert!(!home.shows_setup(1));

    home.press(0, &[(keys::A + 23, false), (keys::BACKSPACE, false)]);
    let (y, z, two) = (keys::A + 24, keys::A + 25, keys::A + 27);
    let (e, s, q) = (keys::A + 4, keys::A + 18, keys::A + 16);
    let us = [(y, false), (e, false), (s, false), (two, true), (z, false)];
    home.press(0, &us);
    assert_eq!(written(&home), "yes@z");
    home.press(0, &[(keys::BACKSPACE, false)].repeat(5));
    assert_eq!(written(&home), "");
    home.key(0, CONTROL_ESCAPE);
    home.press(0, &[ESCAPE, ESCAPE]);
    home.write(0, "switch keyboard to german\n");
    assert_eq!(home.all[0].app.setup.layout, Layout::German);
    home.write(0, "show unit\n");
    // The log names the version only once.
    home.press(0, &[BACK, BACK, BACK]);
    home.press_at_once(0, ENTER);
    home.operate(0);
    home.press(0, &[(z, false), (e, false), (s, false)]);
    let at = Key {
        usage: q,
        alt_graph: true,
        ..Key::default()
    };
    home.key(0, at);
    home.press(0, &[(y, false)]);
    assert_eq!(written(&home), "yes@z", "the same letters");
    home.press(0, &[(keys::BACKSPACE, false)].repeat(5));

    // The card opens there while the click is on its way.
    let shut_down = home.ask_for_power();
    home.press(0, &[ESCAPE]);
    assert_eq!(home.pink_button(1), None);
    home.release(0, shut_down);
    home.write(0, "shut down");
    assert!(!home.warns(0));
    home.be_late(0);
    home.press_at_once(0, ENTER);
    home.hold(0, shut_down);
    home.release(0, shut_down);
    home.arrive();
    home.pass(1);
    home.assert_sees(0, CLICK_AGAIN);
    assert!(home.warns(0));
    let (left, top, right, bottom) = home.pink_button(1).expect("the card there");
    let middle = (u32::midpoint(left, right), u32::midpoint(top, bottom));
    assert_eq!(shut_down, middle);
    home.press(0, &[ESCAPE]);
    assert_eq!(home.pink_button(1), None);
    assert!(!home.warns(0));

    // The network is gone with the button down.
    let shut_down = home.ask_for_power();
    home.hold(0, shut_down);
    home.is_cut = true;
    home.pass(15);
    home.assert_logged(0, "remote: over: Line");
    home.assert_logged(1, "remote: over: Line");
    home.release(0, shut_down);
    home.pass(45);
    assert!(!home.is_connected(0) && !home.is_connected(1));
    home.is_cut = false;
    home.pass(60);
    assert!(home.is_connected(0) && home.is_connected(1));
    assert!(home.pink_button(1).is_some());

    // And now a click agrees.
    home.press(0, &[TAB, ENTER]);
    home.assert_logged(0, OPERATE);
    home.pass(1);
    let (_, top, right, bottom) = home.pink_button(1).expect("the card there");
    home.click_there(0, (right + 50, u32::midpoint(top, bottom)));
    assert_eq!(home.all[1].restarts_from_afar, 1);
    home.switch_off(1);
    home.pass(1);
    home.switch_on(1);
    home.press(0, &[TAB, ENTER]);
    home.assert_logged(0, OPERATE);
    home.pass(1);
    home.press(0, &[(keys::A + 23, false)]);
    assert_eq!(written(&home), "x");
    home.press(0, &[(keys::BACKSPACE, false)]);
    home.key(0, CONTROL_ESCAPE);
    home.assert_logged(1, "remote: over: Closed");
    home.assert_sees(0, "All parts work.");
}

/// What does not lead to the next field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Astray {
    DroppedTab,
    DroppedClick,
    RefusedTab,
    RefusedEnter,
    RefusedClick,
}

/// Whoever writes a password at once after a Tab or a click must not find it in clear text
/// in the field before.
#[test]
fn what_is_written_after_a_lost_tab_or_click_is_in_no_field() {
    for astray in [
        Astray::DroppedTab,
        Astray::DroppedClick,
        Astray::RefusedTab,
        Astray::RefusedEnter,
        Astray::RefusedClick,
    ] {
        let mut home = Home::operated(2);
        home.with_form(1);
        home.write(0, "anna");
        home.assert_form(1, "anna", "");
        let mut network = home.place_of(1, "Your Wi-Fi");
        network.1 += 30;

        home.be_late(0);
        if matches!(astray, Astray::DroppedTab | Astray::DroppedClick) {
            home.press_at_once(0, (keys::RIGHT, false));
            home.pass(2);
            home.assert_sees(0, "The connection is slow.");
        }
        match astray {
            Astray::DroppedTab | Astray::RefusedTab => home.press_at_once(0, TAB),
            Astray::RefusedEnter => home.press_at_once(0, ENTER),
            Astray::DroppedClick | Astray::RefusedClick => {
                home.hold(0, network);
                home.release(0, network);
            }
        }
        home.write_at_once(0, "secret");
        match astray {
            Astray::DroppedTab | Astray::DroppedClick => {}
            Astray::RefusedTab | Astray::RefusedEnter => home.with_alert(1),
            Astray::RefusedClick => home.ask_there(1, true),
        }
        home.arrive();
        if astray == Astray::RefusedClick {
            home.assert_sees(1, "Study");
            home.ask_there(1, false);
        }
        home.pass(1);
        home.assert_form(1, "anna", "");
        let is_click = matches!(astray, Astray::DroppedClick | Astray::RefusedClick);
        let again = if is_click { CLICK_AGAIN } else { NO_KEY };
        home.assert_sees(0, again);

        // Whoever did not read it and goes on writes nowhere, even with a space.
        home.write(0, "secret and more");
        home.assert_form(1, "anna", "");
        home.assert_sees(0, again);

        // Then they stop, and read it.
        home.pass(1);
        match astray {
            Astray::DroppedTab | Astray::RefusedTab => home.press(0, &[TAB]),
            Astray::DroppedClick | Astray::RefusedClick => home.click_there(0, network),
            Astray::RefusedEnter => {
                home.press(0, &[ENTER]);
                home.assert_sees(1, "Leave the cable where it is.");
                home.assert_sees(0, "You operate kitchen.");
                continue;
            }
        }
        home.assert_sees(0, "You operate kitchen.");
        home.write(0, "harbour");
        home.assert_form(1, "anna", "harbour");
    }
}

/// The answer comes in the middle of the next word, and nobody has read it at the next Tab.
#[test]
fn whoever_writes_on_after_a_lost_tab_or_click_does_not_end_up_one_field_too_early() {
    for is_click in [false, true] {
        let mut home = Home::operated(2);
        home.with_form(1);
        home.write(0, "anna");
        let mut network = home.place_of(1, "Your Wi-Fi");
        network.1 += 30;

        home.be_late(0);
        if is_click {
            home.hold(0, network);
            home.release(0, network);
        } else {
            home.press_at_once(0, TAB);
        }
        home.write_at_once(0, "ho");
        if is_click {
            home.ask_there(1, true);
        } else {
            home.with_alert(1);
        }
        home.arrive();
        home.ask_there(1, false);
        home.pass(1);
        home.assert_sees(0, if is_click { CLICK_AGAIN } else { NO_KEY });
        home.write_at_once(0, "me");
        home.press_at_once(0, TAB);
        home.write(0, "secret");
        home.assert_form(1, "anna", "");
        home.assert_sees(
            0,
            if is_click {
                CLICK_AGAIN
            } else {
                CLICK_SOMEWHERE
            },
        );
        home.click_there(0, network);
        home.assert_sees(0, "You operate kitchen.");
        home.write(0, "home");
        home.assert_form(1, "anna", "home");
    }
}

/// Seven Tabs, one after another, and the first one is refused. Whoever is so quick has not
/// read it, and all the others lead one field too short.
#[test]
fn whoever_presses_tab_after_tab_does_not_end_up_one_field_too_early() {
    for count in [6, 10] {
        let mut home = Home::operated(2);
        home.with_refused_tab();
        home.arrive();
        for _ in 0..count {
            home.pass_ms(200);
            home.press_at_once(0, TAB);
        }
        home.pass_ms(200);
        home.write(0, "secret");
        home.assert_form(1, "anna", "");
        home.assert_sees(0, CLICK_SOMEWHERE);
    }
}

/// To press the last one again would be wrong: that one worked, or it is a space or a letter.
#[test]
fn the_person_reads_what_really_helps_after_a_lost_tab() {
    for after in [keys::RIGHT, keys::SPACE, keys::A] {
        let mut home = Home::operated(2);
        home.with_refused_tab();
        // Now it is for the picture with the alert, but before the answer.
        home.pass_ms(600);
        home.press_at_once(0, (after, false));
        home.arrive();
        home.pass(3);
        home.assert_sees(0, CLICK_SOMEWHERE);
        let mut network = home.place_of(1, "Your Wi-Fi");
        network.1 += 30;
        home.click_there(0, network);
        home.assert_sees(0, "You operate kitchen.");
        home.write(0, "harbour");
        home.assert_form(1, "anna", "harbour");
    }
}

/// The first one did what the person wanted, and the second one is refused.
#[test]
fn whoever_clicks_or_presses_twice_out_of_habit_goes_on() {
    let mut home = Home::operated(2);
    home.with_form(1);
    home.press(0, &[ESCAPE]);
    let pair = home.place_of(1, "Pair");
    home.do_again(2, |home| {
        home.hold(0, pair);
        home.release(0, pair);
    });
    home.assert_sees(0, "You operate kitchen.");
    home.write(0, "anna");
    home.assert_form(1, "anna", "");

    // The same with Enter, and the button is still selected.
    home.press(0, &[ESCAPE]);
    assert!(!home.sees(1).contains("Password of the Wi-Fi"));
    home.do_again(2, |home| home.press_at_once(0, ENTER));
    home.assert_sees(0, "You operate kitchen.");
    home.write(0, "berta");
    home.assert_form(1, "berta", "");

    let mut home = Home::operated(2);
    home.click_there(0, GEAR);
    assert_eq!(home.all[1].app.view, View::Setup);
    home.do_again(3, |home| home.press_at_once(0, ESCAPE));
    home.assert_sees(0, "You operate kitchen.");
    home.write(0, "hello you");
    assert_eq!(home.all[1].app.editor.text(), "hello you");
}

/// It opens by itself, and goes away by itself. Meanwhile, it takes the Tab.
#[test]
fn a_card_of_this_computer_that_takes_the_tab_is_no_way_into_the_wrong_field() {
    let mut home = Home::operated(2);
    home.with_form(1);
    home.write(0, "anna");
    home.ask_there(0, true);
    home.pass(1);
    home.assert_sees(0, "May Study see this screen?");
    home.press(0, &[TAB]);
    home.ask_there(0, false);
    home.pass(1);
    home.assert_sees(0, CLICK_SOMEWHERE);
    home.write(0, "secret");
    home.assert_form(1, "anna", "");
    let mut network = home.place_of(1, "Your Wi-Fi");
    network.1 += 30;
    home.click_there(0, network);
    home.assert_sees(0, "You operate kitchen.");
    home.write(0, "harbour");
    home.assert_form(1, "anna", "harbour");
}

/// So many letters wait that the Tab finds no room.
#[test]
fn a_tab_that_finds_no_room_is_no_hole_in_a_text() {
    let mut home = Home::operated(2);
    home.with_form(1);
    home.write(0, "an");
    home.be_late(0);
    home.press_at_once(0, (keys::RIGHT, false));
    home.pass(2);
    for _ in 0..32 {
        home.write_at_once(0, "x");
        home.press_at_once(0, (keys::BACKSPACE, false));
    }
    home.press_at_once(0, TAB);
    home.write_at_once(0, "se");
    home.arrive();
    home.pass(1);
    home.assert_sees(0, NO_KEY);
    home.write(0, "cret");
    home.assert_form(1, "an", "");
    home.pass(1);
    home.press(0, &[TAB]);
    home.write(0, "harbour");
    home.assert_form(1, "an", "harbour");
}

/// The person far away has waited, as they were asked to, and nothing of theirs is lost.
#[test]
fn after_somebody_there_chose_another_field_letters_wait_for_a_click() {
    let mut home = Home::operated(2);
    home.with_form(1);
    home.write(0, "anna");
    let mut network = home.place_of(1, "Your Wi-Fi");
    network.1 += 30;
    home.press(0, &[TAB, TAB]);
    home.click(1, network);
    home.pass(1);
    home.assert_sees(0, "Somebody at kitchen is using it.");
    home.pass(3);
    home.assert_sees(0, CLICK_SOMEWHERE);
    home.write(0, "secret");
    home.assert_form(1, "anna", "");
    home.click_there(0, network);
    home.assert_sees(0, "You operate kitchen.");
    home.write(0, "harbour");
    home.assert_form(1, "anna", "harbour");
}

/// The picture there changes with each key, and each answer takes a moment.
#[test]
fn fast_typing_from_field_to_field_loses_nothing() {
    for is_late in [false, true] {
        let mut home = Home::operated(2);
        home.with_form(1);
        for round in 0..4 {
            for (at, key) in ["an", "\t", "home", "\u{8}"].into_iter().enumerate() {
                if is_late {
                    home.be_late(0);
                }
                match key {
                    "\t" => home.press_at_once(0, TAB),
                    "\u{8}" => home.press_at_once(0, BACK),
                    _ => home.write_at_once(0, key),
                }
                let port = 10 + round * 4 + at as u32;
                let state = PluggedState::Silent;
                let name = format!("Board {port}");
                let plugged = Plugged { port, name, state };
                home.all[1].app.device(DevicesEvent::Plugged(plugged));
                home.now += STEP;
                home.turn();
                home.arrive();
            }
        }
        home.pass(1);
        home.assert_form(1, "anananan", "homehomehomehome");
        home.assert_sees(0, "You operate kitchen.");
    }
}
