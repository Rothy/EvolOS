use super::*;
use crate::{CAME, Heard, SILENCE, Talk};
use evolos_protocol::{RemoteEnd, RemoteSecret};
use miniz_oxide::deflate::compress_to_vec;
use std::collections::HashMap;

/// The same numbers in each run, so a failure can be repeated.
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, end: usize) -> usize {
        (self.next() >> 20) as usize % end
    }

    fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }
}

fn random(bytes: &mut [u8]) -> bool {
    getrandom::fill(bytes).is_ok()
}

/// The copy that the display makes, and what it has not said about it yet.
struct Display {
    dice: Dice,
    width: usize,
    height: usize,
    points: Vec<u32>,
    unsaid: Option<Area>,
    scene: u64,
    /// The copy as it was with each scene.
    past: HashMap<u64, Vec<u32>>,
    /// Draws only a few colors, so that old pictures come back. Otherwise, each point
    /// is the number of the scene that drew it.
    has_few_colors: bool,
}

impl Display {
    fn draw(&mut self) {
        self.scene += 1;
        let (x, y) = (self.dice.below(self.width), self.dice.below(self.height));
        let most = if self.dice.one_in(4) { 5000 } else { 40 };
        let width = 1 + self.dice.below(most.min(self.width - x));
        let height = 1 + self.dice.below(most.min(self.height - y));
        let color = if self.has_few_colors {
            // The byte in front of red means nothing.
            0xAB00_0000 | self.dice.below(3) as u32
        } else {
            self.scene as u32
        };
        // Sometimes the scene changes without a new point.
        if !self.dice.one_in(5) {
            for row in y..y + height {
                self.points[row * self.width + x..][..width].fill(color);
            }
        }
        let area = Area {
            x: x as u32,
            y: y as u32,
            width: width as u32,
            height: height as u32,
        };
        self.unsaid = Some(self.unsaid.map_or(area, |unsaid| unsaid.union(area)));
        if !self.has_few_colors {
            self.past.insert(self.scene, self.points.clone());
        }
    }

    fn tell(&mut self, sender: &mut Sender, now: Duration) {
        if let Some(area) = self.unsaid.take() {
            let (number, asks) = (self.scene, false);
            sender.drawn(area, Scene { number, asks }, now);
        }
    }
}

/// Both sides, and a line between them that is as slow as the test wants.
struct World {
    display: Display,
    sender: Sender,
    shown: Talk<ToLooker, ToShown>,
    receiver: Receiver,
    looker: Talk<ToShown, ToLooker>,
    to_looker: Vec<u8>,
    to_shown: Vec<u8>,
    now: Duration,
    came: u32,
    seen: u32,
    pictures: u32,
}

impl World {
    fn new(seed: u64, width: usize, height: usize, has_few_colors: bool) -> World {
        let grid = Grid::new(width as u32, height as u32).unwrap();
        let secret = RemoteSecret([9; 32]);
        let (mut looker, first) = Talk::look(&secret, random).unwrap();
        let mut shown = Talk::show(secret, random);
        shown.arrived(&first);
        let Some(Heard::Open(answer)) = shown.hear().unwrap() else {
            panic!("it does not begin");
        };
        looker.arrived(&answer);
        looker.hear().unwrap();
        let mut sender = Sender::new(grid);
        sender.sent(shown.sent(), Duration::ZERO);
        let mut display = Display {
            dice: Dice::new(seed),
            width,
            height,
            points: vec![0; width * height],
            unsaid: Some(Area {
                x: 0,
                y: 0,
                width: width as u32,
                height: height as u32,
            }),
            scene: 0,
            past: HashMap::new(),
            has_few_colors,
        };
        display.past.insert(0, display.points.clone());
        World {
            display,
            sender,
            shown,
            receiver: Receiver::default(),
            looker,
            to_looker: Vec::new(),
            to_shown: Vec::new(),
            now: Duration::ZERO,
            came: 0,
            seen: 0,
            pictures: 0,
        }
    }

    /// One step at the computer that is shown. Returns whether there may be more.
    fn send(&mut self, draws_meanwhile: bool) -> bool {
        let display = &mut self.display;
        let copy = |start: usize, line: &mut [u32]| {
            line.copy_from_slice(&display.points[start..][..line.len()]);
            if draws_meanwhile && display.dice.one_in(200) {
                display.draw();
            }
        };
        let message = match self.sender.next(self.now, copy) {
            Step::Say(message) => message,
            Step::Again => return true,
            Step::Nothing => return false,
        };
        self.to_looker.extend(self.shown.write(&message).unwrap());
        self.sender.sent(self.shown.sent(), self.now);
        assert!(self.sender.flow.on_its_way() <= 64 << 10);
        true
    }

    /// So many bytes arrive at the one that looks.
    fn look(&mut self, count: usize) -> bool {
        let mut has_heard = false;
        let count = count.min(self.to_looker.len());
        let bytes: Vec<u8> = self.to_looker.drain(..count).collect();
        self.looker.arrived(&bytes);
        while let Some(heard) = self.looker.hear().unwrap() {
            let Heard::Message(message) = heard else {
                panic!("{heard:?}");
            };
            has_heard = true;
            if let News::Picture(_) = self.receiver.take(message).unwrap() {
                self.pictures += 1;
                self.check_picture();
            }
        }
        has_heard
    }

    /// The scene is never newer than the picture. So a calm screen is the same on both
    /// sides after each picture.
    fn check_picture(&self) {
        if self.display.has_few_colors {
            return;
        }
        let screen = self.receiver.screen().unwrap();
        let scene = screen.scene().number;
        let past = &self.display.past[&scene];
        for (index, point) in screen.points.iter().enumerate() {
            let point = color(*point);
            assert!(
                point == past[index] || u64::from(point) > scene,
                "{index}: {point} in scene {scene}"
            );
        }
    }

    fn confirm(&mut self, has_seen: bool) {
        let received = self.looker.received();
        if received.wrapping_sub(self.came) >= CAME {
            self.came = received;
            self.answer(ToShown::Came(received));
        }
        let number = self.receiver.screen().map_or(0, Screen::number);
        if has_seen && number != self.seen {
            self.seen = number;
            self.answer(ToShown::Shown(number));
        }
    }

    fn answer(&mut self, message: ToShown) {
        self.to_shown.extend(self.looker.write(&message).unwrap());
    }

    /// So many bytes arrive at the computer that is shown.
    fn hear(&mut self, count: usize) {
        let count = count.min(self.to_shown.len());
        let bytes: Vec<u8> = self.to_shown.drain(..count).collect();
        self.shown.arrived(&bytes);
        while let Some(heard) = self.shown.hear().unwrap() {
            let Heard::Message(message) = heard else {
                panic!("{heard:?}");
            };
            self.sender.hear(&message, self.now).unwrap();
        }
    }

    /// Nobody draws any more, and everything arrives.
    fn calm_down(&mut self) {
        self.display.tell(&mut self.sender, self.now);
        for _ in 0..100_000 {
            let has_more = self.send(false);
            self.look(usize::MAX);
            self.confirm(true);
            let is_quiet = !has_more && self.to_shown.is_empty();
            self.hear(usize::MAX);
            if is_quiet {
                return self.check_same();
            }
        }
        panic!("it never ends");
    }

    fn check_same(&self) {
        let screen = self.receiver.screen().unwrap();
        let there: Vec<u32> = screen.points.iter().map(|point| color(*point)).collect();
        let here = self.display.points.iter().map(|point| point & 0xFF_FFFF);
        assert!(here.eq(there), "the screens differ");
        assert_eq!(screen.scene().number, self.display.scene);
    }
}

fn color([red, green, blue]: Point) -> u32 {
    u32::from_be_bytes([0, red, green, blue])
}

/// The most important one: whatever is drawn, sent, lost in time or confirmed late, a
/// calm screen is the same on both sides, point for point.
#[test]
fn a_calm_screen_is_the_same_on_both_sides() {
    for seed in 0..60 {
        let mut dice = Dice::new(1000 + seed);
        let (width, height) = (1 + dice.below(260), 1 + dice.below(200));
        let mut world = World::new(seed, width, height, seed % 3 == 0);
        for _ in 0..4 {
            // Each part of the way is faster or slower than the others.
            let pace: [usize; 6] = std::array::from_fn(|_| 1 + dice.below(8));
            for _ in 0..600 {
                if dice.one_in(pace[0]) {
                    world.display.draw();
                }
                if dice.one_in(pace[1]) {
                    world.display.tell(&mut world.sender, world.now);
                }
                if dice.one_in(3) {
                    let place = (dice.below(300) as u32, dice.below(300) as u32);
                    world.sender.pointer(place.0, place.1);
                }
                if dice.one_in(pace[2]) {
                    for _ in 0..dice.below(6) {
                        world.send(true);
                    }
                }
                if dice.one_in(pace[3]) {
                    world.look(dice.below(20_000));
                }
                if dice.one_in(pace[4]) {
                    world.confirm(dice.one_in(2));
                }
                if dice.one_in(pace[5]) {
                    world.hear(dice.below(100));
                }
                world.now += Duration::from_millis(dice.below(40) as u64);
            }
            world.calm_down();
        }
        assert!(world.pictures > 4, "{seed}: {}", world.pictures);
    }
}

/// Noise over the whole screen, which does not become smaller.
fn fill_with_noise(display: &mut Display) {
    display.scene += 1;
    for index in 0..display.points.len() {
        display.points[index] = display.dice.next() as u32 >> 8;
    }
    display.unsaid = Some(Area {
        x: 0,
        y: 0,
        width: display.width as u32,
        height: display.height as u32,
    });
}

#[test]
fn every_size_of_a_screen_arrives() {
    for (width, height) in [(1, 1), (64, 64), (65, 1), (1, 129), (4096, 2), (3, 2304)] {
        let mut world = World::new(7, width, height, true);
        fill_with_noise(&mut world.display);
        world.calm_down();
        assert_eq!(world.pictures, 1);
    }
}

#[test]
fn little_leaves_as_long_as_nobody_confirms_anything() {
    let mut world = World::new(1, 640, 480, true);
    for step in 0..2000 {
        if step % 10 == 0 {
            fill_with_noise(&mut world.display);
            world.display.tell(&mut world.sender, world.now);
            world.sender.pointer(step, step);
        }
        world.now += Duration::from_millis(25);
        world.send(false);
    }
    let sent = world.shown.sent();
    assert!(sent <= 64 << 10 && sent > 48 << 10, "{sent}");
    assert_eq!(world.sender.next(world.now, |_, _| ()), Step::Nothing);
    world.calm_down();
}

#[test]
fn two_pictures_leave_as_long_as_nobody_sees_them() {
    let mut world = World::new(2, 300, 200, false);
    for _ in 0..500 {
        world.display.draw();
        world.display.tell(&mut world.sender, world.now);
        world.now += Duration::from_millis(10);
        while world.send(false) {}
        world.look(usize::MAX);
        world.confirm(false);
        world.hear(usize::MAX);
    }
    assert_eq!(world.pictures, 2);
    world.calm_down();
    assert_eq!(world.pictures, 3, "everything since then is one picture");
}

/// 20 KB each second and 200 ms on the way, with a new photo ten times each second.
#[test]
fn a_slow_line_brings_fewer_pictures_and_no_end() {
    const STEP: Duration = Duration::from_millis(20);
    let mut world = World::new(3, 200, 150, true);
    let mut on_the_way: [std::collections::VecDeque<(Duration, Vec<u8>)>; 2] = Default::default();
    let (mut last, mut drawn) = (Duration::ZERO, 0);
    while world.now < Duration::from_secs(120) {
        world.now += STEP;
        if world.now.as_millis().is_multiple_of(100) {
            fill_with_noise(&mut world.display);
            world.display.tell(&mut world.sender, world.now);
            drawn += 1;
        }
        while world.send(false) {}
        // What the test keeps in `to_looker` waits for the line, 400 bytes in each step.
        let count = world.to_looker.len().min(400);
        let there = world.now + Duration::from_millis(200);
        on_the_way[0].push_back((there, world.to_looker.drain(..count).collect()));
        on_the_way[1].push_back((there, std::mem::take(&mut world.to_shown)));
        let [to_looker, to_shown] = &mut on_the_way;
        let due = to_looker.pop_front_if(|(time, _)| *time <= world.now);
        let waiting = std::mem::replace(&mut world.to_looker, due.map_or(vec![], |due| due.1));
        if world.look(usize::MAX) {
            last = world.now;
        }
        world.to_looker = waiting;
        world.confirm(true);
        let due = to_shown.pop_front_if(|(time, _)| *time <= world.now);
        let waiting = std::mem::replace(&mut world.to_shown, due.map_or(vec![], |due| due.1));
        world.hear(usize::MAX);
        world.to_shown = waiting;
        assert!(world.now - last < SILENCE / 2, "{:?} {last:?}", world.now);
    }
    // One picture has 90 KB.
    assert!((15..=30).contains(&world.pictures), "{}", world.pictures);
    assert!(drawn > 1000);
}

#[test]
fn what_did_not_change_is_not_sent_again() {
    let mut world = World::new(4, 640, 480, true);
    world.calm_down();
    let sent = world.shown.sent();
    let all = world.display.scene;
    let whole = Area {
        x: 0,
        y: 0,
        width: u32::MAX,
        height: u32::MAX,
    };
    let scene = Scene {
        number: all,
        asks: false,
    };
    world.sender.drawn(whole, scene, world.now);
    world.calm_down();
    assert_eq!(world.shown.sent(), sent, "not even a picture");
    // A new scene is a picture without a tile, also with an area outside.
    let scene = Scene {
        asks: true,
        ..scene
    };
    let outside = Area { x: 640, ..whole };
    world.sender.drawn(outside, scene, world.now);
    world.calm_down();
    assert_eq!(world.pictures, 2);
    assert_eq!(world.receiver.screen().unwrap().scene(), scene);
    assert!(world.shown.sent() - sent < SMALL as u32);
}

#[test]
fn only_the_newest_place_of_the_pointer_leaves() {
    let mut sender = Sender::new(Grid::new(100, 50).unwrap());
    let next =
        |sender: &mut Sender, ms| sender.next(Duration::from_millis(ms), |_, line| line.fill(0));
    let (width, height) = (100, 50);
    let screen = Step::Say(ToLooker::Screen { width, height });
    assert_eq!(next(&mut sender, 0), screen);
    assert_eq!(
        next(&mut sender, 0),
        Step::Nothing,
        "no picture without a scene"
    );
    sender.pointer(3, 4);
    sender.pointer(100, 9999);
    let place = |x, y| Step::Say(ToLooker::Pointer { x, y });
    assert_eq!(
        next(&mut sender, 1000),
        place(99, 49),
        "it is never outside"
    );
    sender.pointer(5, 5);
    assert_eq!(next(&mut sender, 1001), Step::Nothing);
    let rest = sender.rest(Duration::from_millis(1001));
    assert_eq!(rest, Some(Duration::from_millis(19)));
    sender.pointer(6, 6);
    assert_eq!(next(&mut sender, 1020), place(6, 6));
    assert_eq!(sender.rest(Duration::from_millis(1020)), None);
}

/// A cell has 256 KiB.
#[test]
fn packing_needs_little_of_the_stack() {
    let work = || {
        let mut world = World::new(5, 130, 70, true);
        fill_with_noise(&mut world.display);
        world.calm_down();
    };
    let thread = std::thread::Builder::new().stack_size(224 << 10);
    thread.spawn(work).unwrap().join().unwrap();
}

/// The one that looks at a screen of this size, after the first message.
fn receiver(width: u16, height: u16) -> Receiver {
    let mut receiver = Receiver::default();
    let screen = ToLooker::Screen { width, height };
    assert_eq!(receiver.take(screen), Ok(News::Screen));
    receiver
}

fn tile(place: u16, points: usize) -> ToLooker {
    let data = compress_to_vec(&vec![0x55; 3 * points], 1);
    ToLooker::Tile { place, data }
}

fn picture(number: u32) -> ToLooker {
    let scene = Scene::default();
    ToLooker::Picture { number, scene }
}

const BROKEN: Result<News, Error> = Err(Error::Broken);

#[test]
fn a_tile_is_only_seen_with_its_picture() {
    let mut receiver = receiver(70, 65);
    assert_eq!(receiver.take(tile(3, 6)), Ok(News::Nothing));
    let last = |receiver: &Receiver| receiver.screen().unwrap().line(64)[69];
    assert_eq!(last(&receiver), [0; 3]);
    assert_eq!(receiver.take(picture(1)), Ok(News::Picture(vec![3])));
    assert_eq!(last(&receiver), [0x55; 3]);
    assert_eq!(
        receiver.take(tile(3, 6)),
        Ok(News::Nothing),
        "once for each"
    );
    assert_eq!(receiver.take(picture(2)), Ok(News::Picture(vec![3])));
    assert_eq!(receiver.take(picture(3)), Ok(News::Picture(vec![])));
}

#[test]
fn only_a_screen_of_a_possible_size_begins() {
    let sizes = [(0, 5), (5, 0), (4097, 1), (1, 2305), (u16::MAX, u16::MAX)];
    for (width, height) in sizes {
        let screen = ToLooker::Screen { width, height };
        assert_eq!(Receiver::default().take(screen), BROKEN);
        assert_eq!(Grid::new(width.into(), height.into()), None);
    }
    let mut largest = receiver(MAX_WIDTH, MAX_HEIGHT);
    assert_eq!(largest.take(tile(2303, 64 * 64)), Ok(News::Nothing));
    assert_eq!(largest.take(tile(2304, 64 * 64)), BROKEN);
    let (width, height) = (5, 5);
    let again = ToLooker::Screen { width, height };
    assert_eq!(receiver(5, 5).take(again), BROKEN, "it comes once");
    let pointer = ToLooker::Pointer { x: 0, y: 0 };
    for early in [tile(0, 25), picture(1), pointer] {
        assert_eq!(Receiver::default().take(early), BROKEN);
    }
}

#[test]
fn a_tile_that_makes_no_sense_ends_the_session() {
    let whole = 64 * 64;
    let wrong = [
        ("outside", tile(4, whole)),
        ("far outside", tile(u16::MAX, whole)),
        ("too short", tile(0, whole - 1)),
        ("empty", tile(0, 0)),
        ("too long", tile(0, whole + 1)),
        ("as large as another one", tile(3, whole)),
        ("a bomb", tile(0, 4_000_000)),
    ];
    for (name, message) in wrong {
        let mut receiver = receiver(70, 65);
        assert_eq!(receiver.take(message), BROKEN, "{name}");
        let screen = receiver.screen().unwrap();
        assert!(screen.points.iter().all(|point| *point == [0; 3]));
    }
    let mut twice = receiver(70, 65);
    assert_eq!(twice.take(tile(0, whole)), Ok(News::Nothing));
    assert_eq!(twice.take(tile(0, whole)), BROKEN);

    let ToLooker::Tile { data: right, .. } = tile(0, whole) else {
        panic!("it is a tile");
    };
    let broken = |data: Vec<u8>| receiver(70, 65).take(ToLooker::Tile { place: 0, data });
    assert_eq!(broken(right.clone()), Ok(News::Nothing));
    assert_eq!(broken(Vec::new()), BROKEN);
    assert_eq!(broken([&right[..], &[0]].concat()), BROKEN, "one behind it");
    for end in 0..right.len() {
        assert_eq!(broken(right[..end].into()), BROKEN, "{end}");
    }
    // Empty blocks without an end.
    let empty = [0, 0, 0, 0xFF, 0xFF].repeat(MAX_TILE);
    assert_eq!(broken(empty[..MAX_TILE].into()), BROKEN);
    let last = [1, 0, 0, 0xFF, 0xFF];
    assert_eq!(broken([&empty[..], &last].concat()), BROKEN);
}

#[test]
fn numbers_and_places_have_to_fit() {
    for wrong in [0, 2, u32::MAX] {
        assert_eq!(receiver(5, 5).take(picture(wrong)), BROKEN);
    }
    let mut twice = receiver(5, 5);
    assert!(twice.take(picture(1)).is_ok());
    assert_eq!(twice.take(picture(1)), BROKEN);
    let mut receiver = receiver(5, 6);
    let point = |x, y| ToLooker::Pointer { x, y };
    assert_eq!(receiver.take(point(4, 5)), Ok(News::Pointer));
    assert_eq!(receiver.screen().unwrap().pointer(), Some((4, 5)));
    for (x, y) in [(5, 5), (4, 6), (u16::MAX, u16::MAX)] {
        assert_eq!(receiver.take(point(x, y)), BROKEN);
    }
}

/// Whatever comes, nothing crashes, and nothing grows.
#[test]
fn a_million_hostile_messages_do_no_harm() {
    let mut dice = Dice::new(11);
    let mut receiver = receiver(200, 130);
    let mut number = 0;
    let mut broken = 0;
    for _ in 0..1_000_000 {
        let message = match dice.below(8) {
            0 => ToLooker::Screen {
                width: dice.next() as u16,
                height: dice.next() as u16,
            },
            1 | 2 => {
                let mut data = vec![0; dice.below(40)];
                data.fill_with(|| dice.next() as u8);
                let place = dice.below(14) as u16;
                ToLooker::Tile { place, data }
            }
            3 => {
                let ToLooker::Tile { place, mut data } = tile(dice.below(12) as u16, 64 * 64)
                else {
                    panic!("it is a tile");
                };
                let index = dice.below(data.len());
                data[index] ^= 1 << dice.below(8);
                ToLooker::Tile { place, data }
            }
            4 => ToLooker::Pointer {
                x: dice.below(210) as u16,
                y: dice.below(140) as u16,
            },
            5 => ToLooker::Alive,
            6 => ToLooker::Bye(RemoteEnd::Closed),
            _ => picture(number + 1),
        };
        match receiver.take(message) {
            Ok(News::Picture(places)) => {
                number += 1;
                assert!(places.len() <= 12);
            }
            Ok(_) => {}
            Err(_) => broken += 1,
        }
        let screen = receiver.screen().unwrap();
        assert_eq!(
            (screen.grid().size(), screen.number()),
            ((200, 130), number)
        );
        assert!(screen.places.len() <= 12 && screen.points.len() == 200 * 130);
    }
    assert!(number > 100_000 && broken > 100_000);
}

/// The same as bytes: each of them is changed, cut or made up.
#[test]
fn random_bytes_are_no_messages() {
    let mut dice = Dice::new(12);
    let mut receiver = receiver(200, 130);
    for _ in 0..200_000 {
        let mut bytes = vec![0; dice.below(30)];
        bytes.fill_with(|| dice.next() as u8);
        if let Some(first) = bytes.first_mut() {
            *first %= 7;
        }
        if let Ok((message, _)) = postcard::take_from_bytes::<ToLooker>(&bytes) {
            let _ = receiver.take(message);
        }
    }
    assert_eq!(receiver.screen().unwrap().grid().size(), (200, 130));
}

#[test]
fn a_tile_that_cannot_be_packed_still_arrives() {
    let mut points = vec![0; 3 * TILE * TILE];
    random(&mut points);
    for packed in [Packer::new().pack(&points), stored(&points)] {
        assert!(packed.len() <= MAX_TILE);
        let unpacked = miniz_oxide::inflate::decompress_to_vec(&packed);
        assert_eq!(unpacked.unwrap(), points);
    }
}

/// A screen of a few tiles, and somebody far away who points at it. Nobody reads what
/// leaves, so it leaves only as far as there is room.
struct Pointed {
    sender: Sender,
    points: Vec<u32>,
    now: Duration,
    scene: u64,
}

const SIDE: usize = 3 * TILE;

impl Pointed {
    /// It was calm for long, everything has left, and the pointer has rested in the middle.
    fn new() -> Pointed {
        let side = SIDE as u32;
        let mut test = Pointed {
            sender: Sender::new(Grid::new(side, side).unwrap()),
            points: vec![0; SIDE * SIDE],
            now: Duration::ZERO,
            scene: 0,
        };
        test.draw(1);
        test.leave();
        test.wait(5000);
        test.sender.point(90, 90, test.now);
        test.wait(1000);
        test
    }

    fn wait(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
    }

    /// The middle has this color from now on. The area is that of the whole screen, as if
    /// several were joined.
    fn draw(&mut self, color: u32) {
        for y in TILE..2 * TILE {
            self.points[y * SIDE + TILE..][..TILE].fill(color);
        }
        self.scene += 1;
        self.tell();
    }

    fn tell(&mut self) {
        let whole = Area {
            x: 0,
            y: 0,
            width: SIDE as u32,
            height: SIDE as u32,
        };
        let (number, asks) = (self.scene, false);
        let scene = Scene { number, asks };
        self.sender.drawn(whole, scene, self.now);
        self.watch();
    }

    fn watch(&mut self) {
        let points = &self.points;
        self.sender.watch(|start, line: &mut [u32]| {
            line.copy_from_slice(&points[start..][..line.len()]);
        });
    }

    /// Everything leaves, and somebody sees it. Returns the number of the last picture.
    fn leave(&mut self) -> u32 {
        let points = &self.points;
        loop {
            let copy = |start: usize, line: &mut [u32]| {
                line.copy_from_slice(&points[start..][..line.len()]);
            };
            match self.sender.next(self.now, copy) {
                Step::Say(ToLooker::Picture { number, .. }) => {
                    let shown = ToShown::Shown(number);
                    self.sender.hear(&shown, self.now).unwrap();
                }
                Step::Nothing => return self.sender.flow.last_picture(),
                _ => {}
            }
        }
    }

    fn has_moved(&self, picture: u32) -> bool {
        self.sender.has_moved(90, 90, picture)
    }
}

#[test]
fn a_list_that_moves_below_a_calm_pointer_is_noticed() {
    let mut test = Pointed::new();
    // Areas that are joined say nothing about what is new.
    test.tell();
    assert!(!test.has_moved(1));
    test.draw(2);
    assert!(test.has_moved(1), "also before it leaves");
    test.wait(50);
    test.draw(3);
    test.wait(2000);
    assert_eq!(test.leave(), 2);
    assert!(test.has_moved(1) && !test.has_moved(2));
    assert!(!test.sender.has_moved(5, 5, 1), "it is calm there");
    assert!(!test.sender.has_moved(u32::MAX, u32::MAX, 1));
}

/// A tile waits here for seconds, and still counts from the moment when it changed.
#[test]
fn a_slow_line_does_not_hide_when_something_changed() {
    let mut test = Pointed::new();
    test.draw(2);
    test.wait(900);
    // It moves again. Without the first time, it would look calm.
    test.sender.point(91, 90, test.now);
    test.wait(400);
    test.leave();
    test.wait(500);
    test.sender.point(90, 90, test.now);
    test.wait(400);
    test.draw(3);
    assert!(test.has_moved(2), "calm since 2.2 seconds");

    // A pointer that comes to a tile that changed a moment ago.
    let mut test = Pointed::new();
    test.sender.point(5, 5, test.now);
    test.draw(2);
    test.wait(100);
    test.sender.point(90, 90, test.now);
    test.watch();
    test.wait(500);
    test.draw(3);
    assert!(!test.has_moved(1), "600 ms are not calm");
}

#[test]
fn a_video_a_button_that_changes_its_color_and_a_quick_click_are_no_surprise() {
    let mut test = Pointed::new();
    let mut seen = 1;
    // A video that runs since a while, and a clock with a new second each second.
    for (time, count) in [(40, 100), (990, 10)] {
        for color in 1..count {
            test.draw(color * 7);
            if color > 1 {
                assert!(!test.has_moved(seen), "{time} {color}");
            }
            seen = test.leave();
            test.wait(time);
        }
    }
    let mut test = Pointed::new();
    test.sender.point(95, 90, test.now);
    test.wait(299);
    test.draw(2);
    assert!(!test.has_moved(1), "the pointer did it");
}

#[test]
fn what_is_drawn_while_the_tile_leaves_counts_as_well() {
    let mut test = Pointed::new();
    test.tell();
    // The next area is not here yet, but its points are.
    let middle = TILE * SIDE + TILE;
    test.points[middle..middle + TILE].fill(77);
    test.leave();
    assert!(test.has_moved(1) && !test.has_moved(2));
    test.scene += 1;
    test.tell();
    assert!(!test.has_moved(2), "once");
}

#[test]
fn the_scenes_of_the_last_pictures_are_known() {
    let mut test = Pointed::new();
    for color in 2..=400 {
        test.draw(color);
        assert_eq!(test.leave(), color);
        let number = |picture| test.sender.scene_of(picture).number;
        assert_eq!(number(color), u64::from(color));
        assert_eq!(number(0), 0);
        assert_eq!(
            number(color.saturating_sub(200)),
            color.saturating_sub(200).into()
        );
    }
    assert_eq!(test.sender.scene_of(9).number, 0, "too old");
    assert!(test.sender.has_sent(0) && test.sender.has_sent(400));
    assert!(!test.sender.has_sent(401) && !test.sender.has_sent(5_000_000));
}

/// On a slow line, a dialog can open while a picture leaves. Whoever sees half of it and
/// clicks means nothing that anybody could name.
#[test]
fn a_picture_with_parts_of_two_scenes_belongs_to_none() {
    let mut test = Pointed::new();
    test.draw(2);
    let step = |test: &mut Pointed| {
        let points = &test.points;
        test.sender.next(test.now, |start, line: &mut [u32]| {
            line.copy_from_slice(&points[start..][..line.len()]);
        })
    };
    while !matches!(step(&mut test), Step::Say(ToLooker::Tile { .. })) {}
    test.draw(3);
    while !matches!(step(&mut test), Step::Say(ToLooker::Picture { .. })) {}
    assert_eq!(test.sender.flow.last_picture(), 2);
    assert_eq!(test.sender.scene_of(2).number, 0);
    // The next one is whole again.
    assert_eq!(test.leave(), 3);
    assert_eq!(test.sender.scene_of(3).number, 3);
    assert_eq!(test.sender.scene_of(1).number, 1);
}
