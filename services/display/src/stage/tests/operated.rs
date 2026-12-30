//! Somebody far away uses mouse and keyboard here, together with the people here.

use super::*;
use evolos_protocol::POSITION_MAX;

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

const HELD: Duration = Duration::from_millis(500);

fn pointer(x: u32, y: u32, pressed: bool) -> Hand {
    Hand::Pointer { x, y, pressed }
}

fn letter(usage: u8) -> Hand {
    Hand::Key(Key {
        usage,
        ..Key::default()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    Here,
    Far,
}

type Place = (u32, u32);

/// The program with the window, as the chat understands mouse and keyboard.
#[derive(Default)]
struct Window {
    /// Said to it, and not read.
    comes: VecDeque<WindowEvent>,
    /// Whoever has the button down, and where it went down.
    button: Option<(Who, Place)>,
    /// Let go, and not up since.
    is_let_go: bool,
    presses: Vec<(Who, Place)>,
    clicks: Vec<(Who, Place, Place)>,
    keys: Vec<(Who, u8)>,
    answers: usize,
    all: Vec<WindowEvent>,
}

impl Window {
    /// Does the next thing. Returns the answer, if it needs one.
    fn step(&mut self) -> Option<u32> {
        let event = self.comes.pop_front()?;
        self.all.push(event);
        match event {
            WindowEvent::Pointer { x, y, pressed } => self.point(Who::Here, (x, y), pressed),
            WindowEvent::Key(key) => self.keys.push((Who::Here, key.usage)),
            WindowEvent::Far { count, hand, .. } => {
                match hand {
                    Hand::Pointer { x, y, pressed } => {
                        assert!(!pressed || !self.is_let_go, "a press after it was let go");
                        self.is_let_go = false;
                        self.point(Who::Far, (x, y), pressed);
                    }
                    Hand::Key(key) => self.keys.push((Who::Far, key.usage)),
                    Hand::Wheel(_) => {}
                    Hand::LetGo => {
                        let held = self.button.take();
                        assert!(held.is_none_or(|(who, _)| who == Who::Far));
                        self.is_let_go = true;
                    }
                }
                self.answers += 1;
                return Some(count);
            }
            _ => {}
        }
        None
    }

    fn point(&mut self, who: Who, place: Place, pressed: bool) {
        match (self.button, pressed) {
            (None, true) => {
                self.presses.push((who, place));
                self.button = Some((who, place));
            }
            (Some((by, _)), _) if by != who => {
                panic!("{who:?} does something with the button of {by:?}")
            }
            (Some((_, began)), false) => {
                self.button = None;
                self.clicks.push((who, began, place));
            }
            _ => {}
        }
    }
}

/// The display with its window, as the main program connects them.
struct Desk {
    world: World,
    stage: TestStage,
    remote: Remote,
    window: Window,
    told_pointer: Option<WindowEvent>,
    now: Duration,
    /// Numbers that have left the viewer, and those that the window has not answered.
    sent: u32,
    unanswered: VecDeque<Option<u32>>,
    stops: usize,
}

impl Desk {
    fn new() -> Desk {
        let world = World::new();
        let mut stage = world.stage();
        let remote = Remote::new(&mut stage, &world, What::Operate);
        Desk {
            world,
            stage,
            remote,
            window: Window::default(),
            told_pointer: None,
            now: at(10_000),
            sent: 0,
            unanswered: VecDeque::new(),
            stops: 0,
        }
    }

    fn begin_anew(&mut self) {
        self.remote = Remote::new(&mut self.stage, &self.world, What::Operate);
        self.sent = 0;
    }

    fn is_window_behind(&self) -> bool {
        self.window.comes.len() > ROOM
    }

    fn tell(&mut self, event: WindowEvent) {
        if self.is_window_behind() {
            return;
        }
        self.window.comes.push_back(event);
        match event {
            WindowEvent::Pointer { .. } => self.told_pointer = Some(event),
            WindowEvent::Far {
                hand: Hand::Pointer { .. },
                ..
            } => self.told_pointer = Some(self.stage.input().pointer_event()),
            WindowEvent::Far {
                hand: Hand::LetGo, ..
            } => self.told_pointer = None,
            _ => {}
        }
    }

    fn tell_far(&mut self) {
        while !self.is_window_behind()
            && let Some(event) = self.stage.next_far(self.now)
        {
            let WindowEvent::Far { count, hand, .. } = event else {
                panic!("{event:?}");
            };
            if hand != Hand::LetGo {
                let waits = self.unanswered.is_empty();
                assert!(waits, "it waits for the last answer");
                assert!(!self.stage.is_hand_here(self.now), "{event:?}");
            }
            self.unanswered.push_back(Some(count));
            self.tell(event);
        }
    }

    /// From a keyboard or a mouse here.
    fn real(&mut self, id: SourceId, event: InputEvent) {
        for done in self.stage.event(id, event, self.now) {
            self.pass_on(done);
        }
    }

    fn pass_on(&mut self, done: Done) {
        self.tell_far();
        match done {
            Done::Window(event) => self.tell(event),
            Done::Stopped => self.stops += 1,
        }
    }

    /// The rest of a round of the main program.
    fn round(&mut self) {
        if let Some(done) = self.stage.repeat(self.now) {
            self.pass_on(done);
        }
        self.stage.serve_viewer(self.now);
        self.tell_far();
        self.stage.show_pointer();
        self.tell_far();
        let input = self.stage.input();
        let pointer = input.pointer_event();
        let has_pointer = input.pointer().is_some() || self.told_pointer.is_some();
        if has_pointer && self.told_pointer != Some(pointer) {
            self.tell(pointer);
        }
    }

    /// The window does what it has to do, and answers.
    fn answer(&mut self, missed: Option<Missed>) -> bool {
        if self.window.comes.is_empty() {
            return false;
        }
        if let Some(count) = self.window.step() {
            assert_eq!(self.unanswered.pop_front(), Some(Some(count)));
            self.stage.took(count, missed);
            self.tell_far();
        }
        true
    }

    fn hand(&mut self, hand: Hand) {
        self.sent += 1;
        let request = ShowRequest::Hand {
            count: self.sent,
            scene: 3,
            moved: false,
            hand,
        };
        self.remote.far.borrow_mut().says.push_back(request);
    }

    /// Everybody does everything there is to do.
    fn settle(&mut self) {
        for _ in 0..20_000 {
            self.round();
            let has_done = self.answer(None);
            self.remote.read(ROOM);
            let has_more = !self.remote.far.borrow().says.is_empty();
            if !has_done && !has_more && !self.stage.is_behind() {
                return;
            }
        }
        panic!("it never ends");
    }

    /// The far one does this, and everything happens at once.
    fn far(&mut self, hand: Hand) {
        self.hand(hand);
        self.settle();
    }

    fn wait(&mut self, time: Duration) {
        self.now += time;
        self.settle();
    }

    /// Only what came from far away.
    fn hands(&self) -> Vec<Hand> {
        let all = self.window.all.iter().filter_map(|event| match event {
            WindowEvent::Far { hand, .. } => Some(*hand),
            _ => None,
        });
        all.collect()
    }
}

#[test]
fn everything_from_far_away_arrives_once_and_gets_an_answer() {
    let mut desk = Desk::new();
    let all = [
        pointer(20, 30, false),
        Hand::Wheel(-2),
        letter(keys::A),
        pointer(21, 30, true),
        pointer(21, 30, false),
        letter(keys::ENTER),
    ];
    all.iter().for_each(|hand| desk.hand(*hand));
    desk.round();
    assert_eq!(desk.window.comes.len(), 1, "one after the other");
    // Nothing else happens, and the next one still comes right after the answer.
    for _ in 1..all.len() {
        assert!(desk.answer(None));
        assert_eq!(desk.window.comes.len(), 1);
    }
    desk.answer(Some(Missed::Key));
    desk.settle();
    assert_eq!(desk.hands(), all);
    assert_eq!(desk.window.clicks, [(Who::Far, (21, 30), (21, 30))]);
    let last = desk.remote.took.last();
    assert_eq!(last, Some(&(6, Some(Missed::Key))));
    assert_eq!(desk.remote.pointer, Some((21, 30)), "it is one pointer");
    let is_pointer = |event: &&WindowEvent| matches!(event, WindowEvent::Pointer { .. });
    let pointers = desk.window.all.iter().filter(is_pointer).count();
    assert!(pointers <= 1, "a real one would end the click: {pointers}");
    let devices = WindowEvent::Devices {
        keyboard: false,
        mouse: false,
    };
    assert_eq!(desk.stage.input().devices(), devices);
}

#[test]
fn whoever_only_looks_does_nothing_here() {
    let mut desk = Desk::new();
    desk.remote = Remote::new(&mut desk.stage, &desk.world, What::See);
    for _ in 0..200 {
        desk.hand(pointer(20, 30, true));
        desk.hand(letter(keys::A));
    }
    desk.real(KEYBOARD, key(keys::Z, true));
    desk.real(KEYBOARD, key(keys::Z, false));
    desk.settle();
    assert_eq!(desk.hands(), []);
    assert!(desk.remote.took.is_empty() && desk.remote.hand_here.is_empty());
    assert_eq!(desk.stage.input().pointer(), None);
    assert_eq!(desk.stage.rest(desk.now), None);
}

#[test]
fn a_hand_here_goes_first_and_its_click_counts() {
    let mut desk = Desk::new();
    desk.real(MOUSE, InputEvent::Move { x: 0, y: 0 });
    desk.far(pointer(50, 50, true));
    // Three more are on their way when somebody here presses the button.
    desk.hand(pointer(60, 50, true));
    desk.hand(letter(keys::A));
    desk.round();
    desk.real(MOUSE, button(true));
    desk.real(MOUSE, button(false));
    desk.settle();
    assert_eq!(desk.window.clicks, [(Who::Here, (60, 50), (60, 50))]);
    assert_eq!(desk.window.keys, []);
    assert_eq!(desk.remote.hand_here, [true]);
    let last = desk.remote.took.last();
    assert_eq!(last, Some(&(3, Some(Missed::HandThere))));

    // Still held there. Even after the two seconds, no click comes of it.
    desk.wait(at(1000));
    desk.far(pointer(61, 50, true));
    desk.wait(at(1000));
    assert_eq!(desk.remote.hand_here, [true, false]);
    desk.far(pointer(62, 50, true));
    desk.far(pointer(63, 50, false));
    assert_eq!(desk.window.presses.len(), 2);
    desk.far(pointer(63, 50, true));
    desk.far(pointer(63, 50, false));
    assert_eq!(
        desk.window.clicks.last(),
        Some(&(Who::Far, (63, 50), (63, 50)))
    );
}

/// The window would take a new press for the old one if it never heard of an end.
#[test]
fn the_window_hears_that_a_button_was_up_before_the_next_press() {
    let mut desk = Desk::new();
    desk.far(pointer(50, 50, true));
    desk.real(KEYBOARD, key(keys::A, true));
    desk.real(KEYBOARD, key(keys::A, false));
    desk.far(pointer(50, 50, false));
    desk.wait(at(2000));
    desk.far(pointer(70, 50, true));
    desk.far(pointer(70, 50, false));
    assert_eq!(desk.window.clicks, [(Who::Far, (70, 50), (70, 50))]);
    let missed = Some(Missed::HandThere);
    assert_eq!(
        desk.remote.took,
        [(1, None), (2, missed), (3, None), (4, None)]
    );
}

#[test]
fn it_stays_as_long_as_a_button_here_is_down() {
    let mut desk = Desk::new();
    desk.real(MOUSE, button(true));
    desk.wait(at(60_000));
    assert_eq!(desk.stage.rest(desk.now), None, "nobody knows how long");
    desk.far(pointer(5, 5, false));
    desk.far(letter(keys::A));
    assert_eq!(desk.hands(), []);
    desk.real(MOUSE, button(false));
    desk.settle();
    assert_eq!(desk.stage.rest(desk.now), Some(at(2000)));
    desk.wait(at(2000));
    desk.far(letter(keys::A));
    assert_eq!(desk.window.keys, [(Who::Far, keys::A)]);
    assert_eq!(desk.remote.hand_here, [true, false]);
}

#[test]
fn a_mouse_that_trembles_does_not_end_the_click() {
    let mut desk = Desk::new();
    let tremble = |desk: &mut Desk| {
        for step in [3, -3, 4, -4] {
            desk.real(MOUSE, InputEvent::Move { x: step, y: step });
            desk.settle();
        }
    };
    tremble(&mut desk);
    desk.far(pointer(50, 50, true));
    for _ in 0..8 {
        tremble(&mut desk);
        desk.wait(HELD);
        desk.far(pointer(50, 50, true));
    }
    tremble(&mut desk);
    desk.far(pointer(50, 50, false));
    tremble(&mut desk);
    assert_eq!(desk.window.clicks, [(Who::Far, (50, 50), (50, 50))]);
    assert_eq!(desk.stage.input().pointer(), Some((50, 50)));
    assert!(desk.remote.hand_here.is_empty());
    // Nobody far away does anything any more, so the mouse here moves the pointer again.
    desk.wait(at(2000));
    desk.real(MOUSE, InputEvent::Move { x: 3, y: 0 });
    assert_eq!(desk.stage.input().pointer(), Some((53, 50)));
    // And a real movement is a hand at once.
    desk.far(pointer(50, 50, true));
    for _ in 0..41 {
        desk.real(MOUSE, InputEvent::Move { x: 1, y: 0 });
    }
    desk.settle();
    assert_eq!(desk.remote.hand_here, [true]);
    assert_eq!(desk.window.clicks.len(), 1);
    assert_eq!(desk.window.button, None);
}

/// A tablet and a touch screen say where they are, and not how far they went. What somebody
/// touches there is what they mean, wherever the pointer of the other one is.
#[test]
fn a_touch_here_counts_where_it_is() {
    let place = |x: u32, y: u32| {
        let part = |value: u32, size| (value * u32::from(POSITION_MAX)).div_ceil(size - 1) as u16;
        InputEvent::Position {
            x: part(x, WIDTH),
            y: part(y, HEIGHT),
        }
    };
    let mut desk = Desk::new();
    let mut expected = Vec::new();
    // The first one ever, close to it, and exactly there again.
    for (x, y) in [(20, 20), (24, 22), (24, 22)] {
        desk.far(pointer(100, 50, true));
        desk.real(MOUSE, place(x, y));
        desk.real(MOUSE, button(true));
        desk.real(MOUSE, button(false));
        desk.settle();
        desk.wait(at(2000));
        desk.far(pointer(100, 50, false));
        expected.push((Who::Here, (x, y), (x, y)));
        assert_eq!(desk.window.clicks, expected);
    }
}

#[test]
fn a_button_that_nobody_talks_about_any_more_is_let_go() {
    let mut desk = Desk::new();
    desk.far(pointer(50, 50, true));
    for _ in 0..10 {
        desk.wait(HELD);
        desk.far(pointer(50, 50, true));
    }
    assert_eq!(desk.stage.rest(desk.now), Some(at(2000)));
    desk.wait(at(1999));
    assert!(desk.window.button.is_some());
    desk.wait(at(1));
    assert_eq!(desk.window.button, None);
    assert_eq!(desk.hands().last(), Some(&Hand::LetGo));
    assert_eq!(desk.stage.rest(desk.now), None);
    // It comes after all, and is no click that somebody made.
    desk.far(pointer(50, 50, true));
    desk.far(pointer(50, 50, false));
    assert_eq!(desk.window.clicks, []);
    assert_eq!(desk.window.presses.len(), 1);
    let last = desk.remote.took.last();
    assert_eq!(last, Some(&(desk.sent, None)));
}

/// The connection was gone for a moment. Whoever holds the button there believes in a click.
#[test]
fn whoever_held_a_button_that_was_let_go_hears_it_once() {
    let click = Some(Missed::Click);
    let (held, up) = (pointer(50, 50, true), pointer(50, 50, false));
    for (hands, expected) in [
        (vec![up], vec![(2, click)]),
        (vec![held, held, up], vec![(2, click), (3, None), (4, None)]),
    ] {
        let mut desk = Desk::new();
        desk.far(held);
        desk.wait(at(2000));
        assert_eq!(desk.hands().last(), Some(&Hand::LetGo));
        assert_eq!(desk.remote.took, [(1, None)]);
        hands.into_iter().for_each(|hand| desk.far(hand));
        assert_eq!(desk.remote.took[1..], expected);
        // The next click counts.
        desk.far(held);
        desk.far(up);
        assert_eq!(desk.window.clicks.len(), 1);
        assert_eq!(desk.remote.took.last(), Some(&(desk.sent, None)));
    }
    // The window was lost and not the connection.
    let mut desk = Desk::new();
    desk.far(held);
    desk.stage.window_is_gone();
    desk.window = Window::default();
    desk.far(up);
    assert_eq!(desk.remote.took, [(1, None), (2, click)]);
}

/// The display itself can be late. The places wait in the channel meanwhile.
#[test]
fn a_late_display_does_not_let_go() {
    let mut desk = Desk::new();
    desk.far(pointer(50, 50, true));
    desk.now += at(5000);
    desk.hand(pointer(50, 50, true));
    desk.tell_far();
    desk.settle();
    desk.far(pointer(50, 50, false));
    assert_eq!(desk.window.clicks.len(), 1);
}

#[test]
fn the_end_of_a_session_presses_nothing() {
    let ends: [fn(&mut Desk); 3] = [
        |desk| {
            desk.remote.far.borrow_mut().has_ended = true;
        },
        |desk| {
            desk.real(KEYBOARD, key(keys::LEFT_CONTROL, true));
            desk.real(KEYBOARD, key(keys::ESCAPE, true));
            assert_eq!(desk.stops, 1);
            desk.real(KEYBOARD, key(keys::ESCAPE, false));
            desk.real(KEYBOARD, key(keys::LEFT_CONTROL, false));
        },
        |desk| {
            desk.remote = Remote::new(&mut desk.stage, &desk.world, What::Operate);
        },
    ];
    for end in ends {
        for is_answered in [true, false] {
            let mut desk = Desk::new();
            desk.hand(pointer(50, 50, true));
            desk.round();
            if is_answered {
                desk.settle();
            }
            desk.hand(pointer(50, 50, false));
            desk.hand(letter(keys::A));
            if !is_answered {
                // They are read, and wait for the window.
                desk.round();
            }
            // The end comes together with them.
            desk.remote.far.borrow_mut().says.clear();
            end(&mut desk);
            desk.settle();
            assert_eq!(desk.window.button, None);
            assert_eq!(desk.window.clicks, [], "{is_answered}");
            assert_eq!(desk.window.keys, []);
            assert_eq!(desk.hands().last(), Some(&Hand::LetGo));
        }
    }
}

/// Its numbers begin anew, so a late answer would be about something that it never sent.
#[test]
fn an_answer_for_the_last_session_never_reaches_the_next_one() {
    let mut desk = Desk::new();
    for _ in 0..900 {
        desk.far(Hand::Wheel(1));
    }
    desk.hand(pointer(50, 50, true));
    desk.round();
    desk.begin_anew();
    desk.hand(letter(keys::A));
    desk.round();
    desk.round();
    assert_eq!(desk.window.keys, [], "the window is still busy");
    desk.answer(Some(Missed::Click));
    desk.answer(Some(Missed::Click));
    desk.settle();
    assert_eq!(desk.window.keys, [(Who::Far, keys::A)]);
    assert_eq!(desk.remote.took, [(1, None)]);
}

#[test]
fn a_window_that_hangs_gets_a_limited_row_and_no_half_click() {
    let mut desk = Desk::new();
    desk.hand(letter(keys::A));
    desk.hand(pointer(50, 50, true));
    for _ in 0..2000 {
        desk.hand(pointer(51, 50, true));
        desk.hand(Hand::LetGo);
        desk.hand(pointer(51, 50, false));
        desk.hand(pointer(51, 50, true));
        desk.round();
        desk.remote.read(ROOM);
    }
    assert!(desk.remote.took.is_empty(), "the oldest one has no answer");
    assert!(desk.window.comes.len() <= ROOM + 1);
    let has_ended = |desk: &Desk| desk.remote.far.borrow().says.is_empty();
    while !has_ended(&desk) {
        desk.round();
    }
    desk.settle();
    assert_eq!(desk.remote.took.last().unwrap().0, desk.sent);
    assert!(desk.hands().len() < 400, "{}", desk.hands().len());
    desk.far(pointer(1, 1, false));
    assert_eq!(desk.window.clicks, []);
}

/// A text that goes on after a hole is worse than one that ends.
#[test]
fn after_a_key_that_found_no_room_no_other_one_counts_until_all_is_done() {
    let mut desk = Desk::new();
    // One waits for the window, and the others here.
    let most = 1 + 256;
    for number in 0..most + 3 {
        desk.hand(letter(keys::A + (number % 20) as u8));
    }
    while !desk.remote.far.borrow().says.is_empty() {
        desk.round();
    }
    for _ in 0..most / 2 {
        desk.answer(None);
    }
    // There is room again.
    desk.hand(letter(keys::Z));
    desk.hand(letter(keys::ENTER));
    desk.settle();
    let typed: Vec<u8> = desk.window.keys.iter().map(|(_, usage)| *usage).collect();
    let expected = (0..most).map(|number| keys::A + (number % 20) as u8);
    assert!(typed.into_iter().eq(expected));
    let last = desk.remote.took.last();
    assert_eq!(last, Some(&(desk.sent, Some(Missed::Key))));
    // And now all is done.
    desk.far(letter(keys::Z));
    assert_eq!(desk.window.keys.last(), Some(&(Who::Far, keys::Z)));
    assert_eq!(desk.remote.took.last(), Some(&(desk.sent, None)));
}

#[test]
fn whoever_operates_a_window_that_is_gone_hears_what_was_missed() {
    let click = Some(Missed::Click);
    let cases: [(&[Hand], Option<Missed>); 4] = [
        (&[pointer(5, 5, false), pointer(5, 5, true)], click),
        // Both are missing, but the letter was for where the click leads.
        (&[pointer(5, 5, true), letter(keys::A)], click),
        (&[pointer(5, 5, false), Hand::Wheel(1)], None),
        (&[letter(keys::A), pointer(5, 5, false)], Some(Missed::Key)),
    ];
    for (hands, missed) in cases {
        let mut desk = Desk::new();
        hands.iter().for_each(|hand| desk.hand(*hand));
        desk.round();
        desk.stage.window_is_gone();
        desk.unanswered.clear();
        desk.window = Window::default();
        desk.told_pointer = None;
        desk.settle();
        assert_eq!(desk.remote.took, [(2, missed)], "{hands:?}");
        assert_eq!(desk.hands(), [], "nothing of it reaches the next window");
    }
    // It is still held far away. The new window has never heard of it.
    let mut desk = Desk::new();
    desk.far(pointer(5, 5, true));
    desk.stage.window_is_gone();
    desk.window = Window::default();
    desk.far(pointer(5, 5, true));
    assert_eq!(desk.hands(), []);
}

#[test]
fn a_click_on_the_sign_does_nothing_and_the_session_goes_on() {
    let mut desk = Desk::new();
    // Places from another computer can be anywhere.
    for (x, y) in [(WIDTH - 10, HEIGHT - 10), (u32::MAX, u32::MAX)] {
        desk.far(pointer(x, y, true));
        desk.wait(HELD);
        desk.far(pointer(x, y, true));
        desk.far(pointer(x, y, false));
        let place = (x.min(WIDTH - 1), y.min(HEIGHT - 1));
        assert_eq!(desk.stage.input().pointer(), Some(place));
    }
    let way_out = Key {
        usage: keys::ESCAPE,
        control: true,
        ..Key::default()
    };
    desk.far(Hand::Key(way_out));
    assert!(desk.stage.is_shared() && desk.stops == 0);
    assert_eq!(desk.window.presses, []);
    assert!(desk.remote.took.iter().all(|(_, missed)| missed.is_none()));
    // What began elsewhere ends there as well.
    desk.far(pointer(10, 10, true));
    desk.far(pointer(WIDTH - 10, HEIGHT - 10, false));
    let place = (WIDTH - 10, HEIGHT - 10);
    assert_eq!(desk.window.clicks, [(Who::Far, (10, 10), place)]);
}

#[test]
fn a_viewer_hears_at_once_that_somebody_is_here() {
    let mut desk = Desk::new();
    desk.real(KEYBOARD, key(keys::A, true));
    desk.real(KEYBOARD, key(keys::A, false));
    desk.remote = Remote::new(&mut desk.stage, &desk.world, What::Operate);
    desk.settle();
    assert_eq!(desk.remote.hand_here, [true]);
    // However long it does not read, only the last state counts, and no reason is lost.
    let mut desk = Desk::new();
    let far = desk.remote.far.clone();
    while far.borrow().waiting.is_empty() {
        desk.stage.show(WHOLE);
    }
    desk.hand(letter(keys::ENTER));
    desk.round();
    desk.answer(Some(Missed::Key));
    for number in 0..50 {
        desk.hand(Hand::Wheel(number));
        desk.round();
        desk.answer(None);
        desk.real(KEYBOARD, key(keys::A, true));
        desk.real(KEYBOARD, key(keys::A, false));
        desk.round();
        desk.answer(None);
        desk.now += at(2000);
        desk.round();
    }
    assert_eq!(far.borrow().most_waiting, 1);
    assert!(desk.stage.is_behind());
    desk.settle();
    assert_eq!(desk.remote.took, [(51, Some(Missed::Key))]);
    assert_eq!(desk.remote.hand_here, []);
}

/// What a person far away did, as the view there says it: a press, then its places, then
/// its end.
#[derive(Default)]
struct Person {
    held: Option<Place>,
    presses: Vec<Place>,
    ends: Vec<Place>,
}

/// Nobody presses anything that nobody made, and the hand here always wins.
#[test]
fn whatever_both_do_at_the_same_time() {
    let mut clicks = [0; 2];
    for seed in 1..=150 {
        let mut desk = Desk::new();
        desk.world.is_checked.set(false);
        let mut dice = Numbers(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
        let mut person = Person::default();
        let mut real_presses = Vec::new();
        let mut is_down = false;
        let mut keys_of_far = Vec::new();
        let mut keys_of_here = 0;
        for _ in 0..1500 {
            let place = (dice.below(WIDTH), dice.below(HEIGHT));
            match dice.below(24) {
                0..4 => match person.held.take() {
                    None => {
                        person.held = Some(place);
                        let is_on_sign = desk.stage.is_on_sign(place.0, place.1);
                        if !is_on_sign {
                            person.presses.push(place);
                        }
                        desk.hand(pointer(place.0, place.1, true));
                    }
                    Some(_) => {
                        person.ends.push(place);
                        desk.hand(pointer(place.0, place.1, false));
                    }
                },
                4..7 => {
                    let is_held = person.held.is_some();
                    desk.hand(pointer(place.0, place.1, is_held));
                }
                7 => {
                    // The view is covered. It says that the button is up later.
                    desk.hand(Hand::LetGo);
                }
                8 | 9 => {
                    let usage = keys::A + dice.below(20) as u8;
                    keys_of_far.push(usage);
                    desk.hand(letter(usage));
                }
                10 => desk.hand(Hand::Wheel(1)),
                11 if dice.below(3) == 0 => {
                    is_down = !is_down;
                    let (stops, was_behind) = (desk.stops, desk.is_window_behind());
                    desk.real(MOUSE, button(is_down));
                    if desk.stops > stops {
                        // It was the one on the sign. The next session begins at once.
                        desk.begin_anew();
                        person.held = None;
                    } else if is_down && !was_behind {
                        real_presses.push(desk.stage.input().pointer().unwrap());
                    }
                }
                12 if dice.below(6) == 0 => {
                    let was_behind = desk.is_window_behind();
                    desk.real(KEYBOARD, key(keys::Z, true));
                    desk.real(KEYBOARD, key(keys::Z, false));
                    keys_of_here += usize::from(!was_behind);
                }
                13 | 14 => {
                    let step = |value| i16::try_from(value).unwrap() - 6;
                    let (x, y) = (step(dice.below(13)), step(dice.below(13)));
                    desk.real(MOUSE, InputEvent::Move { x, y });
                }
                15..18 => desk.now += at(dice.below(400).into()),
                18 if dice.below(8) == 0 => desk.now += at(2500),
                19 if dice.below(30) == 0 => {
                    desk.begin_anew();
                    person.held = None;
                }
                20 => {
                    let most = dice.below(9) as usize;
                    desk.remote.read(most);
                }
                _ => {
                    for _ in 0..dice.below(4) {
                        desk.answer(None);
                    }
                }
            }
            desk.round();
        }
        if is_down {
            desk.real(MOUSE, button(false));
        }
        desk.settle();
        desk.wait(at(2000));
        let last = desk.remote.took.last().map_or(0, |(count, _)| *count);
        assert_eq!(last, desk.sent, "{seed}: each one has an answer");
        let counts: Vec<u32> = desk.remote.took.iter().map(|(count, _)| *count).collect();
        assert!(counts.is_sorted_by(|a, b| a < b), "{counts:?}");
        let states = &desk.remote.hand_here;
        assert!(
            states
                .iter()
                .enumerate()
                .all(|(at, it)| *it == (at % 2 == 0))
        );
        assert!(states.len().is_multiple_of(2), "nobody is here any more");
        assert_eq!(desk.window.button, None, "{seed}: nothing stays down");

        let of = |who| {
            let all = desk.window.presses.iter();
            all.filter(move |it| it.0 == who).map(|it| it.1)
        };
        let here: Vec<Place> = of(Who::Here).collect();
        assert_eq!(here, real_presses, "{seed}: each press here counts");
        assert!(is_part_of(of(Who::Far), &person.presses), "{seed}");
        for (who, began, ended) in &desk.window.clicks {
            clicks[usize::from(*who == Who::Far)] += 1;
            if *who == Who::Far {
                assert!(person.presses.contains(began) && person.ends.contains(ended));
            }
        }
        let typed = |who| {
            let all = desk.window.keys.iter();
            all.filter(move |it| it.0 == who).map(|it| it.1)
        };
        assert_eq!(typed(Who::Here).count(), keys_of_here);
        assert!(is_part_of(typed(Who::Far), &keys_of_far), "{seed}");
    }
    assert!(clicks[0] > 500 && clicks[1] > 500, "{clicks:?}");
}

/// In the same order, and none of them twice.
fn is_part_of<T: PartialEq>(some: impl Iterator<Item = T>, all: &[T]) -> bool {
    let mut all = all.iter();
    let mut some = some;
    some.all(|one| all.any(|it| *it == one))
}
