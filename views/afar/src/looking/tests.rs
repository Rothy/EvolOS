use super::*;
use evolos_protocol::{FromView, RemoteSecret, Scene, Seed, What};
use evolos_remote_sdk::{Heard, SILENCE, Talk};
use miniz_oxide::deflate::compress_to_vec;

const SECRET: RemoteSecret = RemoteSecret([5; 32]);
const SIZE: (u32, u32) = (100, 50);

fn random(bytes: &mut [u8]) -> bool {
    getrandom::fill(bytes).is_ok()
}

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn start() -> SessionRequest {
    start_to(What::See)
}

fn start_to(what: What) -> SessionRequest {
    SessionRequest::Start(SessionStart {
        secret: SECRET,
        seed: Seed([1; 32]),
        what,
    })
}

/// The view, and another computer that says what it likes.
struct Test {
    looking: Looking,
    other: Talk<ToLooker, ToShown>,
    memory: Vec<u32>,
    now: Duration,
}

impl Test {
    /// The window is there, and the session has begun.
    fn new() -> Test {
        Test::with(What::See)
    }

    fn with(what: What) -> Test {
        let mut looking = Looking::new(random);
        let (width, height) = SIZE;
        looking.take(ToView::Size { width, height }, at(0));
        looking.take(ToView::Visible(true), at(0));
        assert!(!looking.can_hear());
        looking.request(start_to(what), at(0));
        let mut test = Test {
            looking,
            other: Talk::show(SECRET, random),
            memory: vec![0xBAD; (width * height) as usize],
            now: at(0),
        };
        let first = test.looking.next_bytes(at(0)).unwrap();
        test.other.arrived(&first);
        let Some(Heard::Open(answer)) = test.other.hear().unwrap() else {
            panic!("it does not begin");
        };
        assert_eq!(test.event(), None);
        test.looking.arrived(&answer, at(0));
        assert_eq!(test.event(), Some(SessionEvent::Works));
        test
    }

    fn event(&mut self) -> Option<SessionEvent> {
        self.looking.next_event(false, self.now)
    }

    /// The other computer says this.
    fn say(&mut self, message: ToLooker) {
        let bytes = self.other.write(&message).unwrap();
        self.looking.arrived(&bytes, self.now);
    }

    fn picture(&mut self, number: u32, color: u8) {
        for place in 0..2 {
            let points = 50 * [64, 36][usize::from(place)];
            let data = compress_to_vec(&vec![color; 3 * points], 1);
            self.say(ToLooker::Tile { place, data });
        }
        let scene = Scene::default();
        self.say(ToLooker::Picture { number, scene });
    }

    /// Draws, and the program shows it. Returns whether there was something new.
    fn draw(&mut self) -> bool {
        self.looking.draw(&mut self.memory, self.now);
        let messages = core::iter::from_fn(|| self.looking.viewer.next_message());
        let has_drawn = messages
            .filter(|message| matches!(message, FromView::Drawn { .. }))
            .count()
            > 0;
        if has_drawn {
            self.looking.take(ToView::Shown, self.now);
        }
        has_drawn
    }

    /// What the other computer hears.
    fn heard(&mut self) -> Vec<ToShown> {
        let mut all = Vec::new();
        while let Some(bytes) = self.looking.next_bytes(self.now) {
            self.other.arrived(&bytes);
            while let Some(heard) = self.other.hear().unwrap() {
                let Heard::Message(message) = heard else {
                    panic!("{heard:?}");
                };
                all.push(message);
            }
        }
        all
    }
}

fn screen() -> ToLooker {
    let (width, height) = (100, 50);
    ToLooker::Screen { width, height }
}

fn ended(end: RemoteEnd) -> Option<SessionEvent> {
    Some(SessionEvent::Ended(end))
}

#[test]
fn a_picture_arrives_and_is_confirmed_once_somebody_sees_it() {
    let mut test = Test::new();
    test.say(screen());
    assert!(!test.draw());
    test.picture(1, 0x11);
    assert_eq!(test.heard(), [], "nobody has seen it yet");
    assert!(test.draw());
    assert!(test.memory.iter().all(|point| *point == 0x11_1111));
    assert_eq!(test.heard(), [ToShown::Shown(1)]);
    test.looking.take(ToView::Visible(false), test.now);
    test.picture(2, 0x22);
    assert!(!test.draw());
    assert_eq!(test.heard(), [], "a card of this computer is above it");
    test.looking.take(ToView::Visible(true), test.now);
    assert!(test.draw());
    assert_eq!(test.heard(), [ToShown::Shown(2)]);
    test.now = at(2500);
    assert_eq!(test.heard(), [ToShown::Alive]);
    assert_eq!(test.heard(), []);
}

/// Only the newest numbers leave, however long the connection took nothing.
#[test]
fn what_came_is_confirmed_in_steps() {
    let mut test = Test::new();
    test.say(screen());
    let sent = |test: &Test| test.other.sent();
    let unknown = |test: &mut Test| {
        let place = u16::from(test.other.sent().is_multiple_of(2));
        let data = vec![0; 5000];
        let bytes = test.other.write(&ToLooker::Tile { place, data }).unwrap();
        // Only the bytes count here, so the session does not get to hear the message.
        let session = test.looking.session.as_mut().unwrap();
        session.arrived(&bytes);
        assert!(session.hear(test.now).is_some());
    };
    for _ in 0..3 {
        unknown(&mut test);
        assert_eq!(test.heard(), []);
    }
    unknown(&mut test);
    let first = sent(&test);
    assert_eq!(test.heard(), [ToShown::Came(first)]);
    for _ in 0..20 {
        unknown(&mut test);
    }
    let all = sent(&test);
    assert_eq!(test.heard(), [ToShown::Came(all)]);
}

#[test]
fn everything_hostile_ends_it_and_the_last_picture_stays() {
    let bomb = compress_to_vec(&vec![0; 5_000_000], 1);
    let tile = |place, data| ToLooker::Tile { place, data };
    let good = compress_to_vec(&[9; 3 * 64 * 50], 1);
    let wrong: [&[ToLooker]; 8] = [
        &[screen()],
        &[tile(2, good.clone())],
        &[tile(0, good.clone()), tile(0, good.clone())],
        &[tile(1, good.clone())],
        &[tile(0, bomb[..12_000.min(bomb.len())].into())],
        &[tile(0, vec![0xFF; 100])],
        &[ToLooker::Pointer { x: 100, y: 0 }],
        &[ToLooker::Picture {
            number: 3,
            scene: Scene::default(),
        }],
    ];
    for messages in wrong {
        let mut test = Test::new();
        test.say(screen());
        test.picture(1, 0x11);
        test.draw();
        test.heard();
        for message in messages {
            test.say(message.clone());
        }
        // The rest is too late.
        test.say(ToLooker::Bye(RemoteEnd::Closed));
        let bye = ToShown::Bye(RemoteEnd::Fault);
        assert_eq!(test.heard(), [bye], "{messages:?}");
        assert_eq!(test.event(), ended(RemoteEnd::Fault));
        assert!(test.looking.is_over());
        assert_eq!(test.event(), None);
        let (width, height) = (50, 50);
        test.looking.take(ToView::Size { width, height }, test.now);
        test.memory.fill(0xBAD);
        assert!(test.draw(), "the view still works");
        assert_eq!(test.memory[25 * 50 + 25], 0x11_1111, "{messages:?}");
        test.looking.take(ToView::Check(8), test.now);
        let alive = test.looking.viewer.next_message();
        assert_eq!(alive, Some(FromView::Alive(8)));
    }
}

#[test]
fn a_flood_does_not_pile_up() {
    let mut test = Test::new();
    test.say(screen());
    for number in 1..=20_000 {
        let scene = Scene::default();
        test.say(ToLooker::Picture { number, scene });
        let (x, y) = (number as u16 % 100, number as u16 % 50);
        test.say(ToLooker::Pointer { x, y });
        if number % 1000 == 0 {
            test.draw();
        }
    }
    let heard = test.heard();
    let sent = test.other.sent();
    assert_eq!(heard, [ToShown::Came(sent), ToShown::Shown(20_000)]);
    assert_eq!(test.event(), None);
}

#[test]
fn both_sides_can_end_it() {
    let mut test = Test::new();
    test.say(ToLooker::Bye(RemoteEnd::Replaced("a\u{7}".repeat(999))));
    assert_eq!(test.heard(), []);
    let short = "a".repeat(evolos_protocol::MAX_UNIT_NAME);
    assert_eq!(test.event(), ended(RemoteEnd::Replaced(short)));

    let mut test = Test::new();
    test.looking
        .request(SessionRequest::End(RemoteEnd::Closed), test.now);
    assert_eq!(test.event(), None, "the goodbye comes first");
    assert_eq!(test.heard(), [ToShown::Bye(RemoteEnd::Closed)]);
    assert_eq!(test.looking.next_event(true, test.now), None);
    assert_eq!(test.event(), ended(RemoteEnd::Closed));
    test.looking.request(start(), test.now);
    assert_eq!(test.looking.next_bytes(test.now), None, "there is only one");

    let mut test = Test::new();
    test.looking.line_is_gone(test.now);
    assert_eq!(test.event(), ended(RemoteEnd::Line));
}

#[test]
fn it_ends_without_a_word_from_the_other_side() {
    let mut test = Test::new();
    test.now = SILENCE;
    assert_eq!(test.heard(), [ToShown::Bye(RemoteEnd::Line)]);
    assert_eq!(test.event(), ended(RemoteEnd::Line));

    let mut looking = Looking::new(random);
    assert_eq!(looking.rest(at(0)), None, "it can wait for a yes for ever");
    looking.request(start(), at(500));
    assert_eq!(looking.rest(at(500)), Some(SILENCE));
    looking.next_bytes(at(500));
    assert_eq!(looking.next_bytes(at(500) + SILENCE), None);
    let event = looking.next_event(false, at(500) + SILENCE);
    assert_eq!(event, ended(RemoteEnd::Line));

    // Before there is a session.
    let mut looking = Looking::new(random);
    looking.request(SessionRequest::End(RemoteEnd::Closed), at(0));
    looking.request(start(), at(0));
    assert_eq!(looking.next_event(false, at(0)), ended(RemoteEnd::Closed));
    assert!(looking.is_over() && !looking.can_hear());
}

mod operated;
