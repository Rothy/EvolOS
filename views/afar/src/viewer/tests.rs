use super::*;
use evolos_protocol::Scene;
use evolos_remote_sdk::{Receiver, TILE, ToLooker};
use miniz_oxide::deflate::compress_to_vec;

const NOTHING: u32 = 0xBAD;

/// The view, the other screen and the program with the window.
struct Test {
    viewer: Viewer,
    receiver: Receiver,
    size: (usize, usize),
    number: u32,
    memory: Vec<u32>,
    /// What the program has on the screen: only what it was told to take.
    shown: Vec<u32>,
    said: Vec<FromView>,
    now: Duration,
}

impl Test {
    /// A screen with one picture in this color, and a window that somebody sees.
    fn new(screen: (u16, u16), window: (u32, u32)) -> Test {
        let mut test = Test {
            viewer: Viewer::default(),
            receiver: Receiver::default(),
            size: (screen.0.into(), screen.1.into()),
            number: 0,
            memory: Vec::new(),
            shown: Vec::new(),
            said: Vec::new(),
            now: Duration::ZERO,
        };
        let (width, height) = screen;
        let begin = ToLooker::Screen { width, height };
        test.receiver.take(begin).unwrap();
        test.window(window);
        test.viewer
            .take(ToView::Visible(true), test.receiver.screen());
        test
    }

    fn window(&mut self, (width, height): (u32, u32)) {
        self.memory = vec![NOTHING; (width * height) as usize];
        self.shown = self.memory.clone();
        self.take(ToView::Size { width, height });
    }

    fn take(&mut self, event: ToView) {
        self.viewer.take(event, self.receiver.screen());
    }

    fn tiles(&self) -> usize {
        self.size.0.div_ceil(TILE) * self.size.1.div_ceil(TILE)
    }

    /// These tiles get this color.
    fn picture(&mut self, places: &[u16], color: [u8; 3]) {
        for &place in places {
            let area = self.receiver.screen().unwrap().grid().tile(place.into());
            let points = color.repeat((area.width * area.height) as usize);
            let data = compress_to_vec(&points, 1);
            self.receiver.take(ToLooker::Tile { place, data }).unwrap();
        }
        self.number += 1;
        let (number, scene) = (self.number, Scene::default());
        let picture = ToLooker::Picture { number, scene };
        self.receiver.take(picture).unwrap();
        self.viewer.changed(places);
    }

    fn fill(&mut self, color: [u8; 3]) {
        let places: Vec<u16> = (0..self.tiles() as u16).collect();
        self.picture(&places, color);
    }

    fn pointer_there(&mut self, x: u16, y: u16) {
        self.receiver.take(ToLooker::Pointer { x, y }).unwrap();
    }

    /// Returns the area that the view said it has drawn.
    fn draw(&mut self) -> Option<Area> {
        let screen = self.receiver.screen().unwrap();
        self.viewer.draw(screen, &mut self.memory, self.now);
        let mut drawn = None;
        while let Some(message) = self.viewer.next_message() {
            if let FromView::Drawn { width, area, .. } = message {
                assert!(drawn.is_none() && !area.is_empty());
                let width = width as usize;
                for y in area.y as usize..area.bottom() as usize {
                    let line = y * width + area.x as usize..y * width + area.right() as usize;
                    self.shown[line.clone()].copy_from_slice(&self.memory[line]);
                }
                drawn = Some(area);
            }
            self.said.push(message);
        }
        drawn
    }

    fn draw_and_show(&mut self) -> Option<Area> {
        let drawn = self.draw();
        if drawn.is_some() {
            self.take(ToView::Shown);
        }
        drawn
    }

    fn real_sizes(&mut self) -> Vec<Option<bool>> {
        let all = self.said.drain(..).filter_map(|message| match message {
            FromView::RealSize(state) => Some(state),
            _ => None,
        });
        all.collect()
    }
}

const RED: [u8; 3] = [0xFF, 0, 0];
const BLUE: [u8; 3] = [0, 0, 0xFF];

#[test]
fn only_a_whole_picture_is_drawn() {
    let mut test = Test::new((100, 50), (100, 50));
    test.pointer_there(5, 5);
    assert_eq!(test.draw(), None, "nothing covers the words of the program");
    test.fill(RED);
    let whole = Area {
        x: 0,
        y: 0,
        width: 100,
        height: 50,
    };
    assert_eq!(test.draw(), Some(whole));
    assert_eq!(test.shown[99], 0xFF_0000);
    test.picture(&[1], BLUE);
    let before = test.memory.clone();
    assert_eq!(test.draw(), None, "the program still looks at it");
    assert_eq!(test.memory, before);
    test.take(ToView::Shown);
    let part = Area {
        x: 64,
        width: 36,
        ..whole
    };
    assert_eq!(test.draw(), Some(part));
    assert_eq!(test.shown[99], 0x00_00FF);
    test.take(ToView::Shown);
    assert_eq!(test.draw(), None, "nothing is new");
}

#[test]
fn what_the_person_has_seen_is_never_guessed() {
    let mut test = Test::new((100, 50), (100, 50));
    test.fill(RED);
    test.draw();
    assert_eq!(test.viewer.seen(), 0, "it is only on its way");
    test.fill(BLUE);
    test.take(ToView::Shown);
    assert_eq!(test.viewer.seen(), 1, "not the one that came meanwhile");
    test.draw();
    // The program answers at once for a view that nobody sees.
    test.take(ToView::Visible(false));
    test.take(ToView::Shown);
    assert_eq!(test.viewer.seen(), 1);
    test.fill(RED);
    assert_eq!(test.draw(), None);
    assert_eq!(test.viewer.seen(), 1);
    test.take(ToView::Visible(true));
    assert_eq!(test.viewer.seen(), 1);
    assert!(test.draw().is_some());
    test.take(ToView::Shown);
    assert_eq!(test.viewer.seen(), 3);
    // Another scene without another point is in front of the person already.
    test.picture(&[], RED);
    assert_eq!(test.draw(), None);
    assert_eq!(test.viewer.seen(), 4);
    // The same picture once more, after a card was above it.
    test.take(ToView::Visible(false));
    test.picture(&[], RED);
    assert_eq!((test.draw(), test.viewer.seen()), (None, 4));
    test.take(ToView::Visible(true));
    assert!(test.draw_and_show().is_some());
    assert_eq!(test.viewer.seen(), 5);
}

/// The program can answer the last picture after it asked for a new size, or never.
#[test]
fn an_answer_after_a_new_size_is_for_the_last_picture() {
    let mut test = Test::new((100, 50), (100, 50));
    test.fill(RED);
    test.draw();
    test.fill(BLUE);
    test.window((90, 45));
    assert_eq!(test.draw(), None);
    test.take(ToView::Shown);
    assert_eq!(test.viewer.seen(), 1);
    assert!(test.draw_and_show().is_some());
    assert_eq!(test.viewer.seen(), 2);

    test.fill(RED);
    test.draw();
    test.window((100, 50));
    assert_eq!(test.draw(), None);
    assert_eq!(test.viewer.rest(test.now), Some(LATE));
    test.now += LATE;
    assert!(test.draw().is_some(), "it does not wait for ever");
    assert_eq!((test.viewer.seen(), test.viewer.rest(test.now)), (2, None));
    test.take(ToView::Shown);
    assert_eq!(test.viewer.seen(), 3);
}

#[test]
fn a_new_size_shows_the_last_picture_again() {
    let mut test = Test::new((100, 50), (100, 50));
    test.fill(RED);
    test.draw_and_show();
    test.window((50, 50));
    assert!(test.draw_and_show().is_some());
    assert_eq!(test.shown[0], GROUND);
    assert_eq!(test.shown[25 * 50 + 25], 0xFF_0000);
    let (width, height) = (u32::MAX, u32::MAX);
    test.take(ToView::Size { width, height });
    assert_eq!(test.draw(), None, "there is no room for it");
    let (width, height) = (0, 0);
    test.take(ToView::Size { width, height });
    assert_eq!(test.draw(), None);
}

#[test]
fn the_person_chooses_between_real_size_and_all_of_it() {
    let mut test = Test::new((200, 100), (200, 100));
    test.fill(RED);
    test.draw_and_show();
    assert_eq!(test.real_sizes(), [None], "there is nothing to choose");
    test.window((190, 95));
    test.draw_and_show();
    assert_eq!(test.real_sizes(), [Some(true)], "little is missing");
    test.window((100, 100));
    test.draw_and_show();
    assert_eq!(test.real_sizes(), [Some(false)]);
    assert_eq!(test.shown[0], GROUND);
    test.take(ToView::RealSize(true));
    test.draw_and_show();
    assert_eq!(test.real_sizes(), [Some(true)]);
    assert!(test.shown.iter().all(|point| *point == 0xFF_0000));
    test.window((120, 90));
    test.draw_and_show();
    assert_eq!(test.real_sizes(), [], "the choice stays");
    test.window((300, 300));
    test.draw_and_show();
    assert_eq!(test.real_sizes(), [None]);
    let red = test.shown.iter().filter(|point| **point == 0xFF_0000);
    assert_eq!(red.count(), 200 * 100, "it is never larger");
}

#[test]
fn real_size_follows_both_pointers() {
    let mut test = Test::new((640, 640), (100, 100));
    test.fill(RED);
    test.picture(&[99], BLUE);
    test.take(ToView::RealSize(true));
    test.draw_and_show();
    assert_eq!(test.shown[99 * 100 + 99], 0xFF_0000);
    let pointer = |x, y| ToView::Pointer {
        x,
        y,
        pressed: false,
    };
    test.take(pointer(99, 99));
    test.draw_and_show();
    assert_eq!(test.shown[99 * 100 + 99], 0x00_00FF, "the lower right edge");
    for (x, y) in [(-1, 5), (100, 5), (5, i32::MAX), (i32::MIN, 0)] {
        test.take(pointer(x, y));
        assert_eq!(test.draw(), None, "it has left the window");
    }
    test.pointer_there(0, 0);
    test.draw_and_show();
    assert_eq!(
        test.shown[99 * 100 + 99],
        0xFF_0000,
        "back at the beginning"
    );
    assert_ne!(test.shown[0], 0xFF_0000, "the pointer there is visible");
    // The person moves away from it, and it stays like that.
    test.take(pointer(50, 50));
    test.draw_and_show();
    assert_eq!(test.shown[0], 0xFF_0000);
    assert_eq!(test.draw(), None);
}

#[test]
fn the_program_gets_its_answers_in_order() {
    let mut viewer = Viewer::default();
    viewer.take(ToView::Check(7), None);
    let pointer = ToView::Pointer {
        x: 1,
        y: 1,
        pressed: true,
    };
    viewer.take(pointer, None);
    viewer.take(ToView::Read, None);
    let all: Vec<_> = core::iter::from_fn(|| viewer.next_message()).collect();
    let engine = FromView::Engine(ENGINE.into());
    assert_eq!(all, [engine, FromView::Alive(7)]);
}

/// Whatever happens in between, the window shows the same as if it was drawn at once.
#[test]
fn drawing_only_what_changed_is_enough() {
    let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
    let mut below = |end: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as u32 % end
    };
    for round in 0..40 {
        let screen = (1 + below(400) as u16, 1 + below(300) as u16);
        let mut test = Test::new(screen, (200, 150));
        test.fill(RED);
        for _ in 0..150 {
            match below(12) {
                0..=4 => {
                    let mut places: Vec<u16> = (0..below(3))
                        .map(|_| below(test.tiles() as u32) as u16)
                        .collect();
                    places.sort();
                    places.dedup();
                    let color = [below(256) as u8, below(256) as u8, below(256) as u8];
                    test.picture(&places, color);
                }
                5 | 6 => {
                    let place = (below(screen.0.into()), below(screen.1.into()));
                    test.pointer_there(place.0 as u16, place.1 as u16);
                }
                7 => {
                    let (x, y) = (below(260) as i32 - 30, below(260) as i32 - 30);
                    let pressed = false;
                    test.take(ToView::Pointer { x, y, pressed });
                }
                8 if below(3) == 0 => test.window((1 + below(500), 1 + below(400))),
                8 => test.take(ToView::RealSize(below(2) == 0)),
                9 => test.take(ToView::Visible(below(3) > 0)),
                10 => test.take(ToView::Shown),
                _ => {
                    test.draw();
                }
            }
            test.now += Duration::from_millis(below(30).into());
        }
        // Everything comes to rest.
        test.take(ToView::Visible(true));
        for _ in 0..3 {
            test.now += LATE;
            test.draw();
            test.take(ToView::Shown);
        }
        assert_eq!(test.draw(), None);
        assert_eq!(test.viewer.seen(), test.number);
        let shown = test.shown.clone();
        test.shown.fill(NOTHING);
        test.memory.fill(NOTHING);
        test.viewer.part = None;
        assert!(test.draw().is_some());
        assert!(test.shown == shown, "{round}: {screen:?}");
        assert!(!shown.contains(&NOTHING));
    }
}
