//! A whole session in memory, with the real cell of the other side.

use super::*;
use evolos_afar::Looking;
use evolos_protocol::{Area, FromView, Scene, Seed, SessionStart, ToView, What};

const WIDTH: usize = 300;
const HEIGHT: usize = 200;

fn random(bytes: &mut [u8]) -> bool {
    getrandom::fill(bytes).is_ok()
}

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn start(secret: u8, seed: u8) -> SessionRequest {
    start_to(What::See, secret, seed)
}

fn start_to(what: What, secret: u8, seed: u8) -> SessionRequest {
    SessionRequest::Start(SessionStart {
        secret: RemoteSecret([secret; 32]),
        seed: Seed([seed; 32]),
        what,
    })
}

fn screen() -> ShowEvent {
    ShowEvent::Screen {
        width: WIDTH as u32,
        height: HEIGHT as u32,
    }
}

fn whole() -> Area {
    Area {
        x: 0,
        y: 0,
        width: WIDTH as u32,
        height: HEIGHT as u32,
    }
}

fn ended(end: RemoteEnd) -> Option<SessionEvent> {
    Some(SessionEvent::Ended(end))
}

mod operated;
mod together;

struct World {
    showing: Showing,
    looking: Looking,
    copy: Vec<u32>,
    scene: u64,
    /// The window of the one that looks, as large as the other screen.
    window: Vec<u32>,
    /// On their way in both directions.
    to_looker: VecDeque<Vec<u8>>,
    to_shown: VecDeque<Vec<u8>>,
    dice: u64,
    now: Duration,
}

impl World {
    fn new() -> World {
        World::with(What::See)
    }

    fn with(what: What) -> World {
        let mut showing = Showing::new(random);
        assert_eq!(showing.next(at(0), |_, _| ()), Next::Nothing);
        showing.request(start_to(what, 7, 1), at(0));
        assert_eq!(showing.next_event(false, at(0)), None, "there is no copy");
        assert!(!showing.can_hear());
        showing.show(screen(), at(0));
        assert_eq!(showing.next_event(false, at(0)), Some(SessionEvent::Works));
        let mut looking = Looking::new(random);
        let (width, height) = (WIDTH as u32, HEIGHT as u32);
        looking.take(ToView::Size { width, height }, at(0));
        looking.take(ToView::Visible(true), at(0));
        looking.request(start_to(what, 7, 2), at(0));
        World {
            showing,
            looking,
            copy: vec![0x12_3456; WIDTH * HEIGHT],
            scene: 0,
            window: vec![0; WIDTH * HEIGHT],
            to_looker: VecDeque::new(),
            to_shown: VecDeque::new(),
            dice: 0x9E37_79B9_7F4A_7C15,
            now: at(0),
        }
    }

    fn below(&mut self, end: usize) -> usize {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        (self.dice >> 20) as usize % end
    }

    fn draw(&mut self) {
        let (x, y) = (self.below(WIDTH), self.below(HEIGHT));
        let (width, height) = (1 + self.below(WIDTH - x), 1 + self.below(HEIGHT - y));
        let noise = self.below(3) == 0;
        let color = self.below(1 << 24) as u32;
        for row in y..y + height {
            for column in x..x + width {
                let color = if noise {
                    self.below(1 << 24) as u32
                } else {
                    color
                };
                self.copy[row * WIDTH + column] = color;
            }
        }
        self.tell(Area {
            x: x as u32,
            y: y as u32,
            width: width as u32,
            height: height as u32,
        });
    }

    fn tell(&mut self, area: Area) {
        self.scene += 1;
        let (number, asks) = (self.scene, false);
        let scene = Scene { number, asks };
        let event = ShowEvent::Drawn { area, scene };
        self.showing.show(event, self.now);
    }

    /// The one that is shown does this much. Returns whether there may be more.
    fn show(&mut self, steps: usize) -> bool {
        for _ in 0..steps {
            let copy = &self.copy;
            let read = |start: usize, line: &mut [u32]| {
                line.copy_from_slice(&copy[start..][..line.len()]);
            };
            match self.showing.next(self.now, read) {
                Next::Bytes(bytes) => self.to_looker.push_back(bytes),
                Next::Again => {}
                Next::Nothing => return false,
            }
        }
        true
    }

    /// The one that looks gets so many records, draws and answers.
    fn look(&mut self, count: usize) {
        for _ in 0..count {
            let Some(bytes) = self.to_looker.pop_front() else {
                break;
            };
            for piece in bytes.chunks(800) {
                self.looking.arrived(piece, self.now);
            }
        }
        self.looking.draw(&mut self.window, self.now);
        while let Some(message) = self.looking.viewer.next_message() {
            if let FromView::Drawn { .. } = message {
                self.looking.take(ToView::Shown, self.now);
            }
        }
        while let Some(bytes) = self.looking.next_bytes(self.now) {
            self.to_shown.push_back(bytes);
        }
    }

    fn hear(&mut self) {
        while let Some(bytes) = self.to_shown.pop_front() {
            self.showing.arrived(&bytes, self.now);
        }
    }

    fn calm_down(&mut self) {
        for _ in 0..20_000 {
            let has_more = self.show(4);
            self.look(usize::MAX);
            let is_quiet = !has_more && self.to_shown.is_empty();
            self.hear();
            if is_quiet {
                return;
            }
        }
        panic!("it never ends");
    }

    fn events(&mut self) -> [Option<SessionEvent>; 2] {
        [
            self.showing.next_event(false, self.now),
            self.looking.next_event(false, self.now),
        ]
    }
}

#[test]
fn the_window_shows_the_other_screen_whatever_happens() {
    let mut world = World::new();
    world.tell(whole());
    for round in 0..12 {
        for _ in 0..150 {
            match world.below(10) {
                0 | 1 => world.draw(),
                2 | 3 => {
                    let steps = world.below(9);
                    world.show(steps);
                }
                4 | 5 => {
                    let count = world.below(6);
                    world.look(count);
                }
                6 | 7 => world.hear(),
                8 => {
                    let is_visible = world.below(3) > 0;
                    world.looking.take(ToView::Visible(is_visible), world.now);
                }
                _ => world.now += at(world.dice % 200),
            }
        }
        world.looking.take(ToView::Visible(true), world.now);
        world.calm_down();
        assert!(world.window == world.copy, "{round}");
    }
    let begun = [None, Some(SessionEvent::Works)];
    assert_eq!(world.events(), begun, "nothing has ended it");
    let (pictures, bytes) = world.showing.sent();
    assert!(pictures > 12 && bytes > 100_000, "{pictures} {bytes}");
}

#[test]
fn an_hour_without_a_change_does_not_end_it() {
    let mut world = World::new();
    world.tell(whole());
    world.calm_down();
    let (pictures, _) = world.showing.sent();
    for _ in 0..3600 {
        world.now += at(1000);
        world.calm_down();
    }
    assert_eq!(world.showing.sent().0, pictures);
    assert_eq!(world.events(), [None, Some(SessionEvent::Works)]);
    // Everything that both said still adds up.
    world.draw();
    world.calm_down();
    assert!(world.window == world.copy);
}

#[test]
fn nobody_who_looks_away_gets_pictures() {
    let mut world = World::new();
    world.tell(whole());
    world.calm_down();
    let (seen, _) = world.showing.sent();
    world.looking.take(ToView::Visible(false), world.now);
    let before = world.window.clone();
    for _ in 0..50 {
        world.draw();
        world.calm_down();
    }
    assert_eq!(world.showing.sent().0, seen + 2);
    assert!(world.window == before);
    world.looking.take(ToView::Visible(true), world.now);
    world.calm_down();
    assert!(world.window == world.copy);
}

#[test]
fn each_side_hears_why_the_other_one_ended_it() {
    let reason = || RemoteEnd::Replaced("Study".into());
    let mut world = World::new();
    world.tell(whole());
    world.calm_down();
    assert_eq!(world.events(), [None, Some(SessionEvent::Works)]);
    world.draw();
    world.show(2);
    world
        .showing
        .request(SessionRequest::End(reason()), world.now);
    assert!(world.showing.next_event(false, world.now).is_none());
    world.calm_down();
    assert_eq!(world.events(), [ended(reason()), ended(reason())]);
    assert!(world.showing.is_over() && world.looking.is_over());
    world.draw();
    assert!(!world.show(9) && world.to_looker.is_empty());

    let mut world = World::new();
    world.calm_down();
    world.events();
    let end = SessionRequest::End(RemoteEnd::Closed);
    world.looking.request(end, world.now);
    world.calm_down();
    let both = [ended(RemoteEnd::Closed), ended(RemoteEnd::Closed)];
    assert_eq!(world.events(), both);
}

#[test]
fn it_ends_without_the_other_side() {
    let mut world = World::new();
    world.showing.line_is_gone(at(5));
    assert_eq!(
        world.showing.next_event(true, at(5)),
        ended(RemoteEnd::Line)
    );

    // Nobody says anything after the yes.
    let mut world = World::new();
    let rest = world.showing.rest(at(0)).unwrap();
    assert_eq!(rest, at(10_000));
    world.now = rest;
    assert!(!world.show(1));
    assert_eq!(world.events()[0], ended(RemoteEnd::Line));

    // Somebody who does not know the secret.
    let mut world = World::new();
    world.showing.arrived(&[0, 48], at(5));
    world.showing.arrived(&[3; 48], at(5));
    assert_eq!(world.events()[0], ended(RemoteEnd::Fault));
}

#[test]
fn a_screen_without_a_copy_is_refused() {
    let large = ShowEvent::Screen {
        width: 5120,
        height: 1440,
    };
    for event in [large, ShowEvent::TooLarge] {
        for starts_first in [true, false] {
            let mut showing = Showing::new(random);
            if starts_first {
                showing.request(start(7, 1), at(0));
            }
            showing.show(event, at(0));
            if !starts_first {
                showing.request(start(7, 1), at(0));
            }
            let event = showing.next_event(false, at(0));
            assert_eq!(event, Some(SessionEvent::TooLarge));
            assert!(showing.is_over() && !showing.can_hear());
        }
    }
    // The end can come before the beginning.
    let mut showing = Showing::new(random);
    showing.request(SessionRequest::End(RemoteEnd::Closed), at(0));
    showing.request(start(7, 1), at(0));
    showing.show(screen(), at(0));
    assert_eq!(showing.next_event(false, at(0)), ended(RemoteEnd::Closed));
    assert_eq!(showing.next_event(false, at(0)), None);
}

/// Whoever looks cannot make this computer send without a limit, or crash it.
#[test]
fn a_hostile_looker_only_ends_its_own_session() {
    use evolos_remote_sdk::{Heard, Talk};
    for wrong in [
        ToShown::Came(u32::MAX),
        ToShown::Came(1_000_000),
        ToShown::Shown(3),
        ToShown::Shown(u32::MAX),
    ] {
        let mut world = World::new();
        world.tell(whole());
        let secret = RemoteSecret([7; 32]);
        let (mut other, first) = Talk::look(&secret, random).unwrap();
        world.showing.arrived(&first, at(0));
        world.show(100);
        for bytes in world.to_looker.drain(..) {
            other.arrived(&bytes);
            while other.hear().unwrap().is_some() {}
        }
        let bytes = other.write(&wrong).unwrap();
        world.showing.arrived(&bytes, at(0));
        world.show(100);
        let mut last = None;
        for bytes in world.to_looker.drain(..) {
            other.arrived(&bytes);
            while let Some(heard) = other.hear().unwrap() {
                last = Some(heard);
            }
        }
        let bye = ToLooker::Bye(RemoteEnd::Fault);
        assert_eq!(last, Some(Heard::Message(bye)), "{wrong:?}");
        assert_eq!(world.events()[0], ended(RemoteEnd::Fault));
    }
}
