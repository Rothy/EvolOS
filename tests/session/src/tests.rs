use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use evolos_manager::session::{self, Cells, Part};

use crate::{
    Area, FromManager, FromView, Handle, Hands, InputEvent, Link, MAX_TEXT, Missed, PassedEvent,
    PassedRequest, Registers, RemoteEnd, RemoteSecret, RemoteSide, Scene, Screen, Seed, Service,
    SessionEvent, SessionRequest, SessionStart, ShowEvent, ShowRequest, ToManager, ToView, VERSION,
    What, WindowEvent, WindowRequest,
    api::{Error, Rights},
    kernel::{self, Cell},
    keys,
};
use RemoteSide::{Looker, Shown};

const WIDTH: u32 = 320;
const HEIGHT: u32 = 200;
const SCREEN: Screen = Screen {
    width: WIDTH,
    height: HEIGHT,
    stride: WIDTH,
    blue_first: true,
};
const WHOLE: Area = Area {
    x: 0,
    y: 0,
    width: WIDTH,
    height: HEIGHT,
};
const POINTS: usize = (WIDTH * HEIGHT) as usize;
const BOTH: Rights = Rights::READ.union(Rights::WRITE);
const PATIENCE: Duration = Duration::from_secs(30);
/// The color of the frame in services/display/src/sign.rs.
const FRAME: u32 = 0xF2_C14E;

mod operated;

type Manager = Link<FromManager, ToManager>;

struct Running {
    /// Its other channels close with it, and then this one.
    cell: Cell,
    manager: Manager,
}

impl Running {
    fn new(program: fn()) -> Running {
        let (cell, manager) = kernel::start(program);
        let manager = Link::new(manager);
        Running { cell, manager }
    }

    fn connect(&mut self, service: Service, channel: Handle) -> Result<(), Error> {
        let version = VERSION;
        let message = FromManager::Connect { service, version };
        self.manager.give(&message, channel, BOTH)
    }
}

/// One small cell, as `devices` and the network see it.
#[derive(Default)]
struct Side {
    devices: Option<Link<SessionRequest, SessionEvent>>,
    events: Vec<SessionEvent>,
    line: Option<Link<PassedEvent, PassedRequest>>,
    /// On the way to it.
    comes: VecDeque<Vec<u8>>,
}

/// A computer that looks at itself, over a network that is only here.
struct World {
    display: Running,
    remote: Option<Running>,
    view: Option<Running>,
    sides: [Side; 2],
    pixels: Registers<'static>,
    keyboard: Link<InputEvent, WindowEvent>,
    window: Link<WindowRequest, WindowEvent>,
    /// What came for mouse and keyboard, in its order.
    input: Vec<WindowEvent>,
    /// Whether the window answers what comes from far away, and what it answers.
    answers: bool,
    missed: Option<Missed>,
    hands: Vec<Hands>,
    surface: *mut u32,
    /// The display still copies from the window.
    is_busy: bool,
    keys: usize,
    scene: u64,
    /// The chat with its view.
    chat: Option<Link<ToView, FromView>>,
    picture: Registers<'static>,
    pictures: usize,
    alive: Vec<u32>,
    stops: usize,
}

impl Cells for World {
    type Channel = Handle;

    fn channel(&mut self) -> Result<(Handle, Handle), Error> {
        Handle::channel()
    }

    fn connect(&mut self, cell: Part, service: Service, channel: Handle) -> Result<(), Error> {
        match (cell, service) {
            (Part::Display, _) => self.display.connect(service, channel)?,
            (Part::Remote, _) => self.remote.as_mut().unwrap().connect(service, channel)?,
            (Part::View(_), _) => self.view.as_mut().unwrap().connect(service, channel)?,
            (Part::Devices, Service::Session(side)) => {
                self.side(side).devices = Some(Link::new(channel));
            }
            (Part::Network, Service::PassedLine(side)) => {
                self.side(side).line = Some(Link::new(channel));
            }
            other => panic!("{other:?}"),
        }
        Ok(())
    }

    fn start_remote(&mut self) -> Result<(), Error> {
        assert!(self.remote.is_none(), "the last one is gone");
        self.remote = Some(Running::new(crate::remote::start));
        Ok(())
    }

    fn end_remote(&mut self) {
        self.remote = None;
    }

    fn is_remote_running(&self) -> bool {
        self.remote.is_some()
    }

    fn tell_stopped(&mut self) {
        self.stops += 1;
    }
}

fn start(what: What) -> SessionRequest {
    SessionRequest::Start(SessionStart {
        secret: RemoteSecret([7; 32]),
        seed: Seed([3; 32]),
        what,
    })
}

impl World {
    /// The display works, and its window has a picture.
    fn new() -> World {
        kernel::boot();
        let mut display = Running::new(crate::display::start);
        let memory = Handle::memory(4 * POINTS as u64).unwrap();
        let pixels = Registers::map_to_read(&memory).unwrap();
        let screen = FromManager::Screen(SCREEN);
        display.manager.give(&screen, memory, BOTH).unwrap();
        let (keyboard, there) = Handle::channel().unwrap();
        display.connect(Service::Input, there).unwrap();
        let (window, there) = Handle::channel().unwrap();
        display.connect(Service::Window, there).unwrap();
        let mut window: Link<WindowRequest, WindowEvent> = Link::new(window);
        let surface = loop {
            crate::wait(&[window.handle()], Some(PATIENCE)).unwrap();
            if let Some((WindowEvent::Surface { width, height }, memory)) =
                window.receive().unwrap()
            {
                assert_eq!((width, height), (WIDTH, HEIGHT));
                break memory.unwrap().map(true).unwrap().cast();
            }
        };
        let mut world = World {
            display,
            remote: None,
            view: None,
            sides: Default::default(),
            pixels,
            keyboard: Link::new(keyboard),
            window,
            input: Vec::new(),
            answers: true,
            missed: None,
            hands: Vec::new(),
            surface,
            is_busy: false,
            keys: 0,
            scene: 0,
            chat: None,
            picture: pixels,
            pictures: 0,
            alive: Vec::new(),
            stops: 0,
        };
        let devices = InputEvent::Devices {
            keyboard: true,
            mouse: false,
        };
        world.keyboard.send(&devices).unwrap();
        world.fill(WHOLE, 0x10_2030);
        world
    }

    /// Somebody looks, as far as the first picture.
    fn seen() -> World {
        World::with(What::See)
    }

    fn with(what: What) -> World {
        let mut world = World::new();
        world.look(what);
        // With mouse and keyboard, the pointer of that computer is in it as well.
        world.until("the first picture", |world| match what {
            What::See => world.is_same(),
            What::Operate => world.pictures > 0,
        });
        assert_eq!(world.side(Shown).events, [SessionEvent::Works]);
        assert_eq!(world.side(Looker).events, [SessionEvent::Works]);
        world
    }

    /// In the order of a real session.
    fn look(&mut self, what: What) {
        self.open_view();
        self.open(what);
        self.tell(Shown, &start(what));
        self.until("the other screen", |world| {
            !world.side(Shown).events.is_empty()
        });
        if self.side(Shown).events == [SessionEvent::Works] {
            self.tell(Looker, &start(what));
        }
    }

    fn open_view(&mut self) {
        self.view = Some(Running::new(crate::afar::start));
        let (chat, there) = Handle::channel().unwrap();
        let view = self.view.as_mut().unwrap();
        view.connect(Service::View, there).unwrap();
        self.sides[1] = Side::default();
        assert_eq!(session::look(self, 0), Ok(()));
        let mut chat = Link::new(chat);
        let memory = Handle::memory(4 * POINTS as u64).unwrap();
        self.picture = Registers::map_to_read(&memory).unwrap();
        let (width, height) = (WIDTH, HEIGHT);
        let size = ToView::Size { width, height };
        chat.give(&size, memory, BOTH).unwrap();
        chat.send(&ToView::Visible(true)).unwrap();
        self.chat = Some(chat);
    }

    fn open(&mut self, what: What) {
        self.sides[0] = Side::default();
        assert_eq!(session::open(self, what), Ok(()));
    }

    fn side(&mut self, side: RemoteSide) -> &mut Side {
        match side {
            Shown => &mut self.sides[0],
            Looker => &mut self.sides[1],
        }
    }

    fn tell(&mut self, side: RemoteSide, request: &SessionRequest) {
        let devices = self.side(side).devices.as_mut();
        devices.expect("it is connected").send(request).unwrap();
    }

    fn until(&mut self, what: &str, is_there: impl Fn(&mut World) -> bool) {
        let end = Instant::now() + PATIENCE;
        loop {
            self.turn();
            if is_there(self) {
                return;
            }
            let log = kernel::log();
            assert!(Instant::now() < end, "never seen: {what}, {log:#?}");
            crate::sleep(Duration::from_millis(1));
        }
    }

    /// Everybody around the cells does what there is to do.
    fn turn(&mut self) {
        while let Some((message, _)) = self.display.manager.receive().unwrap() {
            assert_eq!(message, ToManager::StopRemote);
            session::stop(self);
        }
        while let Some((event, _)) = self.window.receive().unwrap() {
            match event {
                WindowEvent::Shown => self.is_busy = false,
                WindowEvent::Key(_) => {
                    self.keys += 1;
                    self.input.push(event);
                }
                WindowEvent::Pointer { .. } | WindowEvent::Wheel(_) => self.input.push(event),
                WindowEvent::Far { count, .. } => {
                    self.input.push(event);
                    if self.answers {
                        self.took(count);
                    }
                }
                _ => {}
            }
        }
        for side in &mut self.sides {
            while let Some(devices) = &mut side.devices {
                match devices.receive() {
                    Ok(Some((event, _))) => side.events.push(event),
                    Ok(None) => break,
                    Err(_) => side.devices = None,
                }
            }
        }
        self.carry(0, 1);
        self.carry(1, 0);
        while let Some(chat) = &mut self.chat
            && let Ok(Some((message, _))) = chat.receive()
        {
            match message {
                FromView::Drawn { .. } => {
                    self.pictures += 1;
                    chat.send(&ToView::Shown).unwrap();
                }
                FromView::Alive(number) => self.alive.push(number),
                FromView::Hands(hands) => self.hands.push(hands),
                _ => {}
            }
        }
        for running in [&mut self.remote, &mut self.view] {
            if running.as_mut().is_some_and(|it| it.cell.has_ended()) {
                *running = None;
            }
        }
    }

    /// From one small cell to the other one. What was said before the end arrives.
    fn carry(&mut self, from: usize, to: usize) {
        let mut is_over = self.sides[from].line.is_none();
        while let Some(line) = &mut self.sides[from].line {
            match line.receive() {
                Ok(Some((PassedRequest::Send(bytes), _))) => {
                    assert!(bytes.len() <= MAX_TEXT);
                    self.sides[to].comes.push_back(bytes);
                }
                Ok(None) => break,
                Err(_) => {
                    self.sides[from].line = None;
                    is_over = true;
                }
            }
        }
        let has_left = self.sides[from].devices.is_none();
        let Side { line, comes, .. } = &mut self.sides[to];
        let Some(open) = line else {
            return;
        };
        let mut is_closed = open.flush().is_err();
        while !is_closed
            && !open.is_behind()
            && let Some(bytes) = comes.pop_front()
        {
            is_closed = open.send(&PassedEvent::Data(bytes)).is_err();
        }
        let has_all = comes.is_empty() && !open.is_behind();
        // Before a session, only one side is connected.
        if is_over && has_all && has_left {
            *line = None;
        }
    }

    /// The window is done with the one from far away that has this number.
    fn took(&mut self, count: u32) {
        let missed = self.missed;
        let took = WindowRequest::Took { count, missed };
        self.window.send(&took).unwrap();
    }

    fn fill(&mut self, area: Area, color: u32) {
        self.until("the last picture", |world| !world.is_busy);
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                // SAFETY: Inside of the window. The display only looks at it.
                unsafe {
                    let place = self.surface.add((y * WIDTH + x) as usize);
                    place.write_volatile(color + (x ^ y));
                }
            }
        }
        self.scene += 1;
        let (number, asks) = (self.scene, false);
        let scene = Scene { number, asks };
        self.window.send(&WindowRequest::Scene(scene)).unwrap();
        self.window.send(&WindowRequest::Damage(area)).unwrap();
        self.is_busy = true;
    }

    fn is_same(&mut self) -> bool {
        let is_same = |at: usize| {
            // SAFETY: Inside of the window, which only this thread changes.
            let there = unsafe { self.surface.add(at).read_volatile() };
            self.picture.read(4 * at) == there
        };
        !self.is_busy && (0..POINTS).all(is_same)
    }

    fn has_frame(&self) -> bool {
        let corners = [0, WIDTH as usize - 1, POINTS - 1];
        corners.iter().all(|at| self.pixels.read(4 * at) == FRAME)
    }

    fn press(&mut self, usage: u8) {
        for pressed in [true, false] {
            let key = InputEvent::Key { usage, pressed };
            self.keyboard.send(&key).unwrap();
        }
    }

    /// Control + Escape.
    fn stop_here(&mut self) {
        for (usage, pressed) in [(keys::LEFT_CONTROL, true), (keys::ESCAPE, true)] {
            let key = InputEvent::Key { usage, pressed };
            self.keyboard.send(&key).unwrap();
        }
    }
}

fn ended(end: RemoteEnd) -> SessionEvent {
    SessionEvent::Ended(end)
}

#[test]
fn the_screen_arrives_and_every_change_too() {
    let mut world = World::seen();
    assert!(world.has_frame(), "and the picture is without it");
    let log = kernel::log();
    let first = log
        .iter()
        .filter(|line| *line == "the first picture is here");
    assert_eq!(first.count(), 1, "tests/qemu/sees.py waits for this line");
    for round in 0..40 {
        let area = Area {
            x: round * 7,
            y: round * 4,
            width: 40 - round / 2,
            height: 1 + round,
        };
        world.fill(area, 0x40_0000 + round * 0x500);
        if round % 8 == 0 {
            world.until("the change", World::is_same);
        }
    }
    world.until("the last change", World::is_same);
    assert!(world.pictures > 5);
    // The view goes on answering the chat.
    let check = ToView::Check(5);
    world.chat.as_mut().unwrap().send(&check).unwrap();
    world.until("an answer", |world| world.alive == [5]);
}

#[test]
fn a_person_at_the_screen_stops_it() {
    let mut world = World::seen();
    world.press(keys::A);
    world.until("the key in the window", |world| world.keys == 1);
    world.stop_here();
    world.until("the stop", |world| world.stops == 1);
    assert!(world.remote.is_none());
    world.until("no frame", |world| !world.has_frame());
    assert_eq!(world.keys, 1, "the window has not heard of it");
    world.until("the line that tests/qemu/sees.py waits for", |_| {
        let alone = "shows this screen to nobody any more";
        kernel::log().iter().filter(|line| *line == alone).count() == 1
    });
    // The one that looks notices only that the line is gone, and keeps the picture.
    let line = [SessionEvent::Works, ended(RemoteEnd::Line)];
    world.until("the end", |world| world.side(Looker).events == line);
    assert!(world.is_same());
    assert_eq!(world.side(Shown).events, [SessionEvent::Works]);
    let check = ToView::Check(6);
    world.chat.as_mut().unwrap().send(&check).unwrap();
    world.until("an answer", |world| world.alive == [6]);

    // The next one comes at once, and the memory of the copy is used again.
    (world.view, world.chat) = (None, None);
    world.fill(WHOLE, 0x50_1020);
    world.look(What::See);
    world.until("the next picture", World::is_same);
    assert!(world.has_frame());
}

#[test]
fn both_sides_hear_a_goodbye() {
    for (from, to) in [(Looker, Shown), (Shown, Looker)] {
        let mut world = World::seen();
        let why = RemoteEnd::Choice;
        world.tell(from, &SessionRequest::End(why.clone()));
        let expected = [SessionEvent::Works, ended(why)];
        for side in [from, to] {
            world.until("the end", |world| world.side(side).events == expected);
        }
        world.until("the end of the cell", |world| world.remote.is_none());
        world.until("no frame", |world| !world.has_frame());
        let log = kernel::log();
        let is_sum = |line: &String| line.starts_with("sent ") && line.ends_with(" KB");
        assert!(log.iter().any(is_sum), "{log:?}");
        assert!(world.is_same(), "the last picture stays");
    }
}

/// Whoever is there chooses its name, and the log is for everybody.
#[test]
fn no_name_from_the_other_computer_gets_into_the_log() {
    let mut world = World::seen();
    let why = RemoteEnd::Replaced("Study".into());
    world.tell(Shown, &SessionRequest::End(why.clone()));
    let expected = [SessionEvent::Works, ended(why)];
    world.until("the end", |world| world.side(Looker).events == expected);
    let log = kernel::log();
    assert!(log.iter().any(|line| line == "over: Replaced"), "{log:?}");
    assert!(log.iter().all(|line| !line.contains("Study")), "{log:?}");
}

#[test]
fn a_view_that_closes_says_goodbye_by_itself() {
    let mut world = World::seen();
    world.chat = None;
    let closed = [SessionEvent::Works, ended(RemoteEnd::Closed)];
    world.until("the end", |world| world.side(Shown).events == closed);
    world.until("the end of both", |world| {
        world.view.is_none() && world.remote.is_none()
    });
}

/// Only the kernel can promise this, so the right has to be missing.
#[test]
fn nobody_can_write_into_the_copy() {
    let mut world = World::new();
    let (here, there) = Handle::channel().unwrap();
    world.display.connect(Service::Show, there).unwrap();
    let mut show: Link<ShowRequest, ShowEvent> = Link::new(here);
    crate::wait(&[show.handle()], Some(PATIENCE)).unwrap();
    let (event, copy) = show.receive().unwrap().unwrap();
    let (width, height) = (WIDTH, HEIGHT);
    assert_eq!(event, ShowEvent::Screen { width, height });
    let copy = copy.unwrap();
    assert_eq!(copy.map(true), Err(Error::Denied));
    assert!(copy.duplicate(Rights::ALL).is_err());
    let copy = Registers::map_to_read(&copy).unwrap();
    assert_eq!(copy.read(4), 0x10_2030 + 1);
    // Nothing is left in it after the end.
    drop(show);
    world.until("no frame", |world| !world.has_frame());
    assert!((0..POINTS).all(|at| copy.read(4 * at) == 0));
}

#[test]
fn a_screen_without_memory_for_a_copy_is_too_large() {
    let mut world = World::new();
    world.open_view();
    kernel::use_up_memory();
    world.open(What::See);
    world.tell(Shown, &start(What::See));
    world.until("an answer", |world| {
        world.side(Shown).events == [SessionEvent::TooLarge]
    });
    world.until("the end of the cell", |world| world.remote.is_none());
    assert!(!world.has_frame());
    world.fill(WHOLE, 0x20_1020);
    world.until("the display goes on", |world| !world.is_busy);
}
