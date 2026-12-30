use super::*;
use crate::{compose::draw_pointer, sign::Sign};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

const WIDTH: u32 = 200;
const HEIGHT: u32 = 100;
const SCREEN: Screen = Screen {
    width: WIDTH,
    height: HEIGHT,
    // Some screens have a gap at the end of each line.
    stride: WIDTH + 7,
    blue_first: true,
};
const WHOLE: Area = Area {
    x: 0,
    y: 0,
    width: WIDTH,
    height: HEIGHT,
};
const NOW: Duration = Duration::from_secs(1);
/// What a channel of the kernel holds.
const ROOM: usize = 32;
const KEYBOARD: SourceId = 1;
const MOUSE: SourceId = 2;

type Points = Rc<RefCell<Vec<u32>>>;
type TestStage = Stage<Paper, Fake>;

/// Memory that checks the promise of the sign each time something changes in it.
#[derive(Clone)]
struct Paper {
    points: Points,
    world: World,
    is_copy: bool,
}

impl super::Points for Paper {
    fn read(&self, start: usize, line: &mut [u32]) {
        line.copy_from_slice(&self.points.borrow()[start..start + line.len()]);
    }

    fn write(&mut self, start: usize, line: &[u32]) {
        if self.is_copy && self.world.is_checked.get() {
            assert!(self.world.shows_sign(), "a copy before the sign");
        }
        self.points.borrow_mut()[start..start + line.len()].copy_from_slice(line);
        if !self.is_copy && self.world.is_checked.get() && !self.world.shows_sign() {
            assert!(self.world.is_copy_empty(), "a copy without the sign");
        }
    }
}

/// All memory around the display, and the cells `remote`, one after the other.
#[derive(Clone)]
struct World {
    pixels: Points,
    window: Points,
    copy: Rc<RefCell<Option<Points>>>,
    copies: Rc<Cell<usize>>,
    has_memory: Rc<Cell<bool>>,
    /// Looking at the whole screen after each line takes long.
    is_checked: Rc<Cell<bool>>,
}

impl World {
    fn new() -> World {
        let points = |count: u32| Rc::new(RefCell::new(vec![0; count as usize]));
        World {
            pixels: points(SCREEN.stride * HEIGHT),
            window: points(WIDTH * HEIGHT),
            copy: Rc::default(),
            copies: Rc::default(),
            has_memory: Rc::new(Cell::new(true)),
            is_checked: Rc::new(Cell::new(true)),
        }
    }

    fn stage(&self) -> TestStage {
        let paper = |points: &Points| Paper {
            points: points.clone(),
            world: self.clone(),
            is_copy: false,
        };
        Stage::new(SCREEN, paper(&self.pixels), paper(&self.window))
    }

    /// Frame and tab as they have to be. The pointer may be above them.
    fn shows_sign(&self) -> bool {
        self.shows(false) || self.shows(true)
    }

    fn shows(&self, is_operated: bool) -> bool {
        let pixels = self.pixels.borrow();
        let expected = Sign {
            width: WIDTH,
            height: HEIGHT,
            is_operated,
        };
        (0..HEIGHT).all(|y| {
            let mut sign = [0; WIDTH as usize];
            expected.draw(0, y, &mut sign);
            let line = &pixels[(y * SCREEN.stride) as usize..];
            let mut points = sign.iter().zip(line);
            points.all(|(sign, point)| *sign == 0 || sign == point || is_of_pointer(*point))
        })
    }

    fn is_copy_empty(&self) -> bool {
        let copy = self.copy.borrow();
        copy.as_ref()
            .is_none_or(|copy| copy.borrow().iter().all(|point| *point == 0))
    }

    /// The program draws there, and says nothing yet.
    fn draw(&self, area: Area, color: u32) {
        let mut window = self.window.borrow_mut();
        for y in area.y..area.bottom() {
            let start = (y * WIDTH + area.x) as usize;
            window[start..start + area.width as usize].fill(color);
        }
    }

    fn copied(&self) -> Vec<u32> {
        self.copy.borrow().as_ref().unwrap().borrow().clone()
    }
}

fn is_of_pointer(point: u32) -> bool {
    let mut line = [0; 3];
    draw_pointer((0, 0), 0, 2, &mut line);
    line.contains(&point)
}

/// The other end of a channel to the display.
#[derive(Default)]
struct Far {
    arrived: VecDeque<ShowEvent>,
    is_closed: bool,
    has_ended: bool,
    /// What the display kept because nobody read.
    waiting: VecDeque<ShowEvent>,
    most_waiting: usize,
    /// What it says, and the display has not read.
    says: VecDeque<ShowRequest>,
}

struct Fake {
    world: World,
    far: Rc<RefCell<Far>>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.far.borrow_mut().is_closed = true;
    }
}

impl Viewer for Fake {
    type Copy = Paper;

    fn make_copy(&self, points: usize) -> Option<Paper> {
        assert!(self.world.shows_sign(), "memory before the sign");
        self.world.copies.set(self.world.copies.get() + 1);
        let points = Rc::new(RefCell::new(vec![0; points]));
        let copy = self.world.has_memory.get().then_some(points)?;
        *self.world.copy.borrow_mut() = Some(copy.clone());
        Some(Paper {
            points: copy,
            world: self.world.clone(),
            is_copy: true,
        })
    }

    fn give(&mut self, copy: &Paper, screen: Screen) -> Result<(), Error> {
        let is_ready = *copy.points.borrow() == *self.world.window.borrow();
        assert!(is_ready, "given before all of it is there");
        let (width, height) = (screen.width, screen.height);
        self.send(&ShowEvent::Screen { width, height })
    }

    fn send(&mut self, event: &ShowEvent) -> Result<(), Error> {
        let mut far = self.far.borrow_mut();
        if far.has_ended {
            return Err(Error::Closed);
        }
        if far.waiting.is_empty() && far.arrived.len() < ROOM {
            far.arrived.push_back(*event);
        } else {
            far.waiting.push_back(*event);
            far.most_waiting = far.most_waiting.max(far.waiting.len());
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        let mut far = self.far.borrow_mut();
        while far.arrived.len() < ROOM
            && let Some(event) = far.waiting.pop_front()
        {
            far.arrived.push_back(event);
        }
        Ok(())
    }

    fn is_behind(&self) -> bool {
        !self.far.borrow().waiting.is_empty()
    }

    fn receive(&mut self) -> Result<Option<ShowRequest>, Error> {
        let mut far = self.far.borrow_mut();
        match (far.says.pop_front(), far.has_ended) {
            (None, true) => Err(Error::Closed),
            (request, _) => Ok(request),
        }
    }
}

/// The cell `remote` with the picture that it sends away.
struct Remote {
    far: Rc<RefCell<Far>>,
    copy: Rc<RefCell<Option<Points>>>,
    what: What,
    picture: Vec<u32>,
    scene: Scene,
    pointer: Option<(u32, u32)>,
    heard: usize,
    /// The answers, and whether somebody here goes first.
    took: Vec<(u32, Option<Missed>)>,
    hand_here: Vec<bool>,
}

impl Remote {
    fn begin(stage: &mut TestStage, world: &World) -> Remote {
        Remote::new(stage, world, What::See)
    }

    fn new(stage: &mut TestStage, world: &World, what: What) -> Remote {
        let far = Rc::new(RefCell::new(Far::default()));
        let fake = Fake {
            world: world.clone(),
            far: far.clone(),
        };
        let has_memory = world.has_memory.get();
        assert_eq!(stage.begin(fake, what), has_memory);
        assert!(!has_memory || world.shows(what == What::Operate));
        Remote {
            far,
            copy: world.copy.clone(),
            what,
            picture: Vec::new(),
            scene: Scene::default(),
            pointer: None,
            heard: 0,
            took: Vec::new(),
            hand_here: Vec::new(),
        }
    }

    /// Reads this many messages at most, and looks at what is new.
    fn read(&mut self, most: usize) {
        for _ in 0..most {
            let event = self.far.borrow_mut().arrived.pop_front();
            let Some(event) = event else {
                return;
            };
            self.heard += 1;
            match event {
                ShowEvent::Screen { width, height } => {
                    assert_eq!((width, height, self.heard), (WIDTH, HEIGHT, 1));
                    self.picture = vec![1; (width * height) as usize];
                }
                ShowEvent::Drawn { area, scene } => {
                    assert!(self.heard != 2 || area == WHOLE, "all of it comes first");
                    assert!(!area.is_empty() && area.intersection(WHOLE) == area);
                    let copy = self.copy.borrow();
                    let copy = copy.as_ref().unwrap().borrow();
                    for y in area.y..area.bottom() {
                        let start = (y * WIDTH + area.x) as usize;
                        let line = start..start + area.width as usize;
                        self.picture[line.clone()].copy_from_slice(&copy[line]);
                    }
                    self.scene = scene;
                }
                ShowEvent::Pointer { x, y } => self.pointer = Some((x, y)),
                ShowEvent::TooLarge => panic!("there is memory"),
                ShowEvent::Took { count, missed } => {
                    assert!(self.what == What::Operate, "nobody operates it");
                    self.took.push((count, missed));
                }
                ShowEvent::HandHere(is_here) => {
                    assert!(self.what == What::Operate, "nobody operates it");
                    self.hand_here.push(is_here);
                }
            }
        }
    }

    fn is_closed(&self) -> bool {
        self.far.borrow().is_closed
    }
}

/// Numbers that are the same in each run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, end: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % u64::from(end)) as u32
    }

    fn area(&mut self) -> Area {
        let (x, y) = (self.below(WIDTH), self.below(HEIGHT));
        Area {
            x,
            y,
            width: 1 + self.below(WIDTH - x),
            height: 1 + self.below(HEIGHT - y),
        }
    }
}

fn scene(number: u64) -> Scene {
    Scene {
        number,
        asks: false,
    }
}

fn key(usage: u8, pressed: bool) -> InputEvent {
    InputEvent::Key { usage, pressed }
}

fn button(pressed: bool) -> InputEvent {
    InputEvent::Button { button: 0, pressed }
}

fn point_to(stage: &mut TestStage, x: u32, y: u32) {
    let place = |value: u32, size: u32| {
        let most = u32::from(evolos_protocol::POSITION_MAX);
        (value * most).div_ceil(size - 1) as u16
    };
    let position = InputEvent::Position {
        x: place(x, WIDTH),
        y: place(y, HEIGHT),
    };
    stage.event(MOUSE, position, NOW);
    assert_eq!(stage.input().pointer(), Some((x, y)));
    stage.show_pointer();
}

fn press_the_way_out(stage: &mut TestStage) -> Vec<Done> {
    assert_eq!(
        stage.event(KEYBOARD, key(keys::LEFT_CONTROL, true), NOW),
        []
    );
    stage.event(KEYBOARD, key(keys::ESCAPE, true), NOW)
}

mod operated;

#[test]
fn the_sign_is_there_before_the_copy_and_goes_after_it() {
    let world = World::new();
    let mut stage = world.stage();
    world.draw(WHOLE, 0x12_3456);
    stage.show(WHOLE);
    assert!(!world.shows_sign() && world.copy.borrow().is_none());
    // The memory in this test checks each step of all of this.
    let mut remote = Remote::begin(&mut stage, &world);
    assert!(world.shows_sign());
    remote.read(ROOM);
    assert_eq!((remote.heard, &remote.picture), (2, &world.copied()));
    assert_eq!(remote.picture, *world.window.borrow());

    assert_eq!(press_the_way_out(&mut stage), [Done::Stopped]);
    assert!(remote.is_closed() && world.is_copy_empty() && !world.shows_sign());
    world.draw(WHOLE, 0x65_4321);
    stage.show(WHOLE);
    point_to(&mut stage, 50, 50);
    stage.serve_viewer(NOW);
    assert!(world.is_copy_empty(), "nothing gets there after a stop");
    let pixels = world.pixels.borrow();
    assert!(pixels[..WIDTH as usize].iter().all(|p| *p == 0x65_4321));
}

#[test]
fn neither_the_sign_nor_the_pointer_is_in_the_copy() {
    let world = World::new();
    let mut stage = world.stage();
    let mut remote = Remote::begin(&mut stage, &world);
    let tab = stage.canvas.sign().unwrap().tab();
    for (x, y) in [(3, 3), (tab.x + 20, tab.y + 10), (WIDTH - 1, HEIGHT - 1)] {
        point_to(&mut stage, x, y);
        world.draw(WHOLE, 0x01_0203 * (1 + x));
        stage.show(WHOLE);
        assert_eq!(world.copied(), *world.window.borrow());
        remote.read(ROOM);
        assert_eq!(
            remote.pointer,
            Some((x, y)),
            "it comes apart from the picture"
        );
    }
}

/// The window, `remote` and `devices` never read, and nobody here asks them.
#[test]
fn a_person_stops_it_while_nobody_else_does_anything() {
    let ways: [fn(&mut TestStage) -> Vec<Done>; 2] = [press_the_way_out, |stage| {
        let tab = stage.canvas.sign().unwrap().tab();
        point_to(stage, tab.x + tab.width / 2, tab.y + tab.height / 2);
        stage.event(MOUSE, button(true), NOW)
    }];
    for stop in ways {
        let world = World::new();
        let mut stage = world.stage();
        let remote = Remote::begin(&mut stage, &world);
        for number in 0..100 {
            stage.next_scene(scene(number));
            stage.show(WHOLE);
            stage.serve_viewer(NOW);
        }
        assert!(stage.is_behind() && !remote.is_closed());
        assert_eq!(stop(&mut stage), [Done::Stopped]);
        assert!(remote.is_closed() && world.is_copy_empty() && !world.shows_sign());
        assert!(!stage.is_behind() && !stage.is_shared());
    }
}

#[test]
fn what_stops_it_does_nothing_else() {
    let world = World::new();
    let mut stage = world.stage();
    // Without a session, both are for the window.
    let events = press_the_way_out(&mut stage);
    assert!(matches!(events[..], [Done::Window(WindowEvent::Key(_))]));
    stage.event(KEYBOARD, key(keys::ESCAPE, false), NOW);
    stage.event(KEYBOARD, key(keys::LEFT_CONTROL, false), NOW);
    point_to(&mut stage, WIDTH - 10, HEIGHT - 10);
    let pointer = |pressed| {
        Done::Window(WindowEvent::Pointer {
            x: WIDTH - 10,
            y: HEIGHT - 10,
            pressed,
        })
    };
    assert_eq!(stage.event(MOUSE, button(true), NOW), [pointer(true)]);

    // It was down before, so this was no click on the tab.
    let _remote = Remote::begin(&mut stage, &world);
    let other = InputEvent::Button {
        button: 1,
        pressed: true,
    };
    assert_eq!(stage.event(MOUSE, other, NOW), [pointer(true)]);
    assert_eq!(stage.event(MOUSE, button(false), NOW), [pointer(false)]);
    assert!(stage.is_shared());
    assert_eq!(stage.event(MOUSE, button(true), NOW), [Done::Stopped]);
    let sees = |stage: &TestStage| Done::Window(stage.input().pointer_event());
    assert_eq!(sees(&stage), pointer(false), "the window sees no click");
    assert_eq!(stage.event(MOUSE, button(false), NOW), [pointer(false)]);
    assert_eq!(stage.event(MOUSE, button(true), NOW), [pointer(true)]);
    stage.event(MOUSE, button(false), NOW);

    let _remote = Remote::begin(&mut stage, &world);
    let events = stage.event(KEYBOARD, key(keys::ESCAPE, true), NOW);
    assert!(matches!(events[..], [Done::Window(_)]), "without Control");
    stage.event(KEYBOARD, key(keys::ESCAPE, false), NOW);
    assert_eq!(press_the_way_out(&mut stage), [Done::Stopped]);
    assert_eq!(stage.input().next_repeat(), None, "and it does not repeat");
}

#[test]
fn a_viewer_that_does_not_read_misses_nothing_and_holds_nobody_up() {
    let world = World::new();
    let mut stage = world.stage();
    let mut numbers = Numbers(85);
    let mut remote = Remote::begin(&mut stage, &world);
    for round in 1..=600 {
        // Whoever draws may be faster than what it says.
        let area = numbers.area();
        world.draw(area, numbers.below(1 << 24));
        if numbers.below(4) == 0 {
            stage.next_scene(scene(round));
        }
        stage.show(area);
        point_to(&mut stage, numbers.below(WIDTH), numbers.below(HEIGHT));
        // For a long time it reads nothing at all.
        if !(200..400).contains(&round) && numbers.below(3) == 0 {
            remote.read(numbers.below(9) as usize);
        }
        stage.serve_viewer(NOW);
        if round % 100 == 0 && round != 300 {
            while !remote.far.borrow().arrived.is_empty() || stage.is_behind() {
                remote.read(ROOM);
                stage.serve_viewer(NOW);
            }
            assert_eq!(remote.picture, *world.window.borrow(), "round {round}");
            assert_eq!(remote.scene, stage.scene);
            assert_eq!(remote.pointer, stage.input().pointer());
        }
    }
    assert_eq!(remote.far.borrow().most_waiting, 1, "the rest is joined");
}

/// Otherwise a click for the last scene would count for one that nobody saw.
#[test]
fn a_new_scene_never_comes_before_its_picture() {
    let world = World::new();
    let mut stage = world.stage();
    let mut remote = Remote::begin(&mut stage, &world);
    stage.next_scene(scene(1));
    stage.show(WHOLE);
    remote.read(ROOM);
    assert_eq!(remote.scene, scene(1));
    // It does not read, so an old area waits when the next scene is announced.
    for _ in 0..=ROOM + 1 {
        stage.show(WHOLE);
    }
    stage.next_scene(scene(2));
    remote.read(ROOM);
    stage.serve_viewer(NOW);
    remote.read(ROOM);
    assert!(!stage.is_behind());
    assert_eq!(remote.scene, scene(1));
    stage.show(Area {
        width: 1,
        height: 1,
        ..WHOLE
    });
    remote.read(ROOM);
    assert_eq!(remote.scene, scene(2));

    // Whoever comes next hears it at once, and nothing outside of the screen does harm.
    let mut remote = Remote::begin(&mut stage, &world);
    stage.show(Area {
        x: u32::MAX,
        y: 5,
        width: 9,
        height: 9,
    });
    remote.read(ROOM);
    assert_eq!((remote.scene, remote.heard), (scene(2), 2));
}

#[test]
fn it_ends_with_its_viewer() {
    let world = World::new();
    let mut stage = world.stage();
    for is_seen_by_reading in [true, false] {
        let remote = Remote::begin(&mut stage, &world);
        remote.far.borrow_mut().has_ended = true;
        if is_seen_by_reading {
            stage.serve_viewer(NOW);
        } else {
            stage.show(WHOLE);
        }
        assert!(!stage.is_shared() && !world.shows_sign() && world.is_copy_empty());
        let events = press_the_way_out(&mut stage);
        assert!(matches!(events[..], [Done::Window(_)]), "nothing to stop");
        stage.remove(KEYBOARD);
    }
}

#[test]
fn all_viewers_share_one_memory_one_after_the_other() {
    let world = World::new();
    let mut stage = world.stage();
    let mut last: Option<Remote> = None;
    for number in 1..=9 {
        world.draw(WHOLE, number);
        stage.show(WHOLE);
        let mut remote = Remote::begin(&mut stage, &world);
        assert!(last.is_none_or(|last| last.is_closed()));
        remote.read(ROOM);
        assert_eq!(remote.picture, *world.window.borrow());
        last = Some(remote);
    }
    assert_eq!(world.copies.get(), 1);
}

#[test]
fn without_memory_the_viewer_hears_it_and_nothing_stays() {
    let world = World::new();
    let mut stage = world.stage();
    world.has_memory.set(false);
    let remote = Remote::begin(&mut stage, &world);
    assert_eq!(remote.far.borrow().arrived, [ShowEvent::TooLarge]);
    assert!(!stage.is_shared() && !world.shows_sign());
    assert!(!remote.is_closed(), "that would mean a person stopped it");
    let events = press_the_way_out(&mut stage);
    assert!(matches!(events[..], [Done::Window(_)]));

    world.has_memory.set(true);
    let mut next = Remote::begin(&mut stage, &world);
    assert!(remote.is_closed());
    next.read(ROOM);
    assert_eq!(next.picture, *world.window.borrow());
}
