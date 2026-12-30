//! What a session needs around the chat and `devices`: the display, the order in which
//! the manager of the cells does its part, and both small cells. All of it is the real
//! code. Only the channels, the memory and the network are played.

use std::{
    boxed::Box,
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    vec::Vec,
};

use super::*;
use crate::{hosted::Order, scene::news};
use evolos_afar::Looking;
use evolos_cell::api::Error;
use evolos_devices::ForRemote;
use evolos_display::{
    canvas::Points,
    stage::{Done, Stage, Viewer},
};
use evolos_elements::{
    fit::place,
    paint::{Picture, damage},
};
use evolos_fake_device::random;
use evolos_manager::session::{self, Cells, Part};
use evolos_protocol::{
    Area, FromView, Hand, InputEvent, MAX_TEXT, POSITION_MAX, RemoteEnd, RemoteSide,
    Scene as Asked, Screen, Service, SessionEvent, SessionRequest, ShowEvent, ShowRequest, ToView,
    ViewKind, WindowRequest,
};
use evolos_remote::{Next, Showing};

use RemoteSide::{Looker, Shown};

pub(super) const SIZE: (u32, u32) = (1280, 800);
const SCREEN: Screen = Screen {
    width: SIZE.0,
    height: SIZE.1,
    stride: SIZE.0,
    blue_first: true,
};
/// More than one cell ever does before it waits.
const LONGEST: usize = 100_000;

/// Memory that two cells share.
#[derive(Clone)]
struct Paper(Rc<RefCell<Vec<u32>>>);

impl Paper {
    fn new(points: usize) -> Paper {
        Paper(Rc::new(RefCell::new(vec![0; points])))
    }
}

impl Points for Paper {
    fn read(&self, start: usize, line: &mut [u32]) {
        line.copy_from_slice(&self.0.borrow()[start..][..line.len()]);
    }

    fn write(&mut self, start: usize, line: &[u32]) {
        self.0.borrow_mut()[start..][..line.len()].copy_from_slice(line);
    }
}

/// The channel from the display to `remote`. It is closed as soon as only one of both
/// has it.
#[derive(Default)]
struct Show {
    events: RefCell<VecDeque<ShowEvent>>,
    /// The other way.
    requests: RefCell<VecDeque<ShowRequest>>,
    copy: RefCell<Option<Paper>>,
}

struct Remote(Rc<Show>);

impl Viewer for Remote {
    type Copy = Paper;

    fn make_copy(&self, points: usize) -> Option<Paper> {
        Some(Paper::new(points))
    }

    fn give(&mut self, copy: &Paper, screen: Screen) -> Result<(), Error> {
        *self.0.copy.borrow_mut() = Some(copy.clone());
        let (width, height) = (screen.width, screen.height);
        self.send(&ShowEvent::Screen { width, height })
    }

    fn send(&mut self, event: &ShowEvent) -> Result<(), Error> {
        self.0.events.borrow_mut().push_back(*event);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn is_behind(&self) -> bool {
        false
    }

    fn receive(&mut self) -> Result<Option<ShowRequest>, Error> {
        match Rc::strong_count(&self.0) {
            2 => Ok(self.0.requests.borrow_mut().pop_front()),
            _ => Err(Error::Closed),
        }
    }
}

/// What a mouse says at this point of the screen.
fn position(x: u32, y: u32) -> InputEvent {
    let place = |value: u32, size: u32| (value * u32::from(POSITION_MAX)).div_ceil(size - 1) as u16;
    InputEvent::Position {
        x: place(x, SIZE.0),
        y: place(y, SIZE.1),
    }
}

/// The channel of a small cell to `devices`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    Waits,
    Runs,
    Gone,
}

struct SmallCell<T> {
    logic: T,
    channel: Channel,
    /// The number of its connection, once it has one.
    line: Option<u32>,
}

impl<T> SmallCell<T> {
    fn new(logic: T) -> SmallCell<T> {
        SmallCell {
            logic,
            channel: Channel::Waits,
            line: None,
        }
    }
}

struct View {
    looking: Looking,
    window: Vec<u32>,
}

/// Around one computer.
pub(super) struct Screens {
    stage: Stage<Paper, Remote>,
    /// Where the chat draws.
    window: Paper,
    picture: Picture,
    items: Vec<Item>,
    told: Option<Asked>,
    /// What the window knows of the pointer here.
    told_pointer: Option<WindowEvent>,
    remote: Option<SmallCell<Showing>>,
    show: Option<Rc<Show>>,
    /// By their place among the cells for views.
    views: BTreeMap<usize, SmallCell<View>>,
    /// The chat uses the same memory for all of them.
    memory: Option<&'static [AtomicU32]>,
    /// What has arrived on connections that belong to a small cell.
    passed: BTreeMap<u32, VecDeque<Vec<u8>>>,
}

impl Screens {
    pub fn new() -> Screens {
        let points = (SIZE.0 * SIZE.1) as usize;
        let window = Paper::new(points);
        Screens {
            stage: Stage::new(SCREEN, Paper::new(points), window.clone()),
            window,
            picture: Picture::new(SIZE.0 as i32, SIZE.1 as i32),
            items: Vec::new(),
            told: None,
            told_pointer: None,
            remote: None,
            show: None,
            views: BTreeMap::new(),
            memory: None,
            passed: BTreeMap::new(),
        }
    }

    fn is_needed(&self) -> bool {
        self.stage.is_shared() || !self.views.is_empty()
    }

    fn waits(&mut self, side: RemoteSide) -> Option<(&mut Channel, Option<usize>)> {
        self.with(side, Channel::Waits)
    }

    /// The small cell whose channel is in this state, and its place if it is a view.
    fn with(&mut self, side: RemoteSide, state: Channel) -> Option<(&mut Channel, Option<usize>)> {
        match side {
            Shown => self
                .remote
                .as_mut()
                .filter(|cell| cell.channel == state)
                .map(|cell| (&mut cell.channel, None)),
            Looker => {
                let mut views = self.views.iter_mut();
                let (place, cell) = views.rfind(|(_, cell)| cell.channel == state)?;
                Some((&mut cell.channel, Some(*place)))
            }
        }
    }
}

/// The manager of the cells at one computer.
struct Manager<'a>(&'a mut Home, usize);

impl Cells for Manager<'_> {
    type Channel = ();

    fn channel(&mut self) -> Result<((), ()), Error> {
        Ok(((), ()))
    }

    fn connect(&mut self, cell: Part, service: Service, _: ()) -> Result<(), Error> {
        let Manager(home, at) = self;
        match (cell, service) {
            (Part::Devices, Service::Session(side)) => {
                let now = home.clock(*at);
                let effects = home.all[*at].center.session_connected(side, now);
                home.follow(*at, effects);
            }
            (Part::Display, Service::Show) => home.begin_to_show(*at, What::See),
            (Part::Display, Service::Operate) => home.begin_to_show(*at, What::Operate),
            _ => {}
        }
        Ok(())
    }

    fn start_remote(&mut self) -> Result<(), Error> {
        let screens = &mut self.0.all[self.1].screens;
        assert!(screens.remote.is_none(), "the last one is gone");
        screens.remote = Some(SmallCell::new(Showing::new(random)));
        Ok(())
    }

    fn end_remote(&mut self) {
        self.0.end_remote(self.1);
    }

    fn is_remote_running(&self) -> bool {
        self.0.all[self.1].screens.remote.is_some()
    }

    fn tell_stopped(&mut self) {
        let now = self.0.clock(self.1);
        let effects = self.0.all[self.1].center.remote_stopped(now);
        self.0.follow(self.1, effects);
    }
}

impl Home {
    /// What the cell `devices` wants from the others. Returns whether there was anything.
    pub(super) fn serve_devices(&mut self, at: usize) -> bool {
        let mut is_new = false;
        while let Some(what) = self.all[at].center.next_remote() {
            is_new = true;
            match what {
                ForRemote::Open(what) => {
                    let opened = session::open(&mut Manager(self, at), what);
                    assert_eq!(opened, Ok(()));
                }
                ForRemote::Close => self.end_remote(at),
                ForRemote::Say(side, request) => self.say_to_small(at, side, request),
                ForRemote::Drop(side) => {
                    let runs = self.all[at].screens.with(side, Channel::Runs);
                    if let Some((channel, _)) = runs {
                        *channel = Channel::Gone;
                    }
                }
            }
        }
        is_new
    }

    fn say_to_small(&mut self, at: usize, side: RemoteSide, request: SessionRequest) {
        let now = self.clock(at);
        let screens = &mut self.all[at].screens;
        if let SessionRequest::Start(_) = request
            && let Some((channel, _)) = screens.waits(side)
        {
            *channel = Channel::Runs;
        }
        match screens.with(side, Channel::Runs) {
            Some((_, None)) => {
                let remote = screens.remote.as_mut().expect("it runs");
                remote.logic.request(request, now);
            }
            Some((_, Some(place))) => {
                let view = screens.views.get_mut(&place).expect("it runs");
                view.logic.looking.request(request, now);
            }
            None => self.lose_small(at, side),
        }
    }

    fn lose_small(&mut self, at: usize, side: RemoteSide) {
        let now = self.clock(at);
        let effects = self.all[at].center.session_lost(side, now);
        self.follow(at, effects);
    }

    /// The display has got its end of the channel.
    fn begin_to_show(&mut self, at: usize, what: What) {
        self.paint(at);
        let screens = &mut self.all[at].screens;
        let show = Rc::<Show>::default();
        screens.show = Some(show.clone());
        assert!(screens.stage.begin(Remote(show), what));
    }

    fn end_remote(&mut self, at: usize) {
        let now = self.clock(at);
        let screens = &mut self.all[at].screens;
        screens.show = None;
        let Some(remote) = screens.remote.take() else {
            return;
        };
        screens.stage.serve_viewer(now);
        self.small_is_gone(at, Shown, remote.channel, remote.line);
    }

    fn end_view(&mut self, at: usize, place: usize) {
        if let Some(view) = self.all[at].screens.views.remove(&place) {
            self.small_is_gone(at, Looker, view.channel, view.line);
        }
    }

    /// All its channels have closed.
    fn small_is_gone(&mut self, at: usize, side: RemoteSide, channel: Channel, line: Option<u32>) {
        match channel {
            Channel::Waits => self.all[at].center.session_left(side),
            Channel::Runs => self.lose_small(at, side),
            Channel::Gone => {}
        }
        if let Some(line) = line {
            self.all[at].screens.passed.remove(&line);
            self.cut(at, line);
        }
    }

    /// The cell falls over.
    pub(super) fn crash(&mut self, at: usize, side: RemoteSide) {
        match side {
            Shown => self.end_remote(at),
            Looker => {
                let running = self.all[at].screens.with(side, Channel::Runs);
                let place = running.and_then(|(_, place)| place).expect("a view");
                self.end_view(at, place);
                self.all[at].app.view_lost(place);
            }
        }
        self.settle();
    }

    /// This connection is for a small cell from now on.
    pub(super) fn hand_over(&mut self, at: usize, id: u32) {
        if !self.all[at].lines.contains_key(&id) {
            return;
        }
        let screens = &mut self.all[at].screens;
        screens.passed.insert(id, VecDeque::new());
        let line = if id >= FIRST_ACCEPTED {
            screens.remote.as_mut().map(|remote| &mut remote.line)
        } else {
            let mut views = screens.views.values_mut();
            views
                .rfind(|view| view.line.is_none())
                .map(|view| &mut view.line)
        };
        let line = line.expect("a small cell is there");
        assert_eq!(line.replace(id), None, "it has one connection");
    }

    pub(super) fn is_passed(&self, at: usize, id: u32) -> bool {
        self.all[at].screens.passed.contains_key(&id)
    }

    /// Bytes from the small cell with this connection.
    fn send(&mut self, at: usize, id: u32, bytes: &[u8]) {
        let Some(&(other, there)) = self.all[at].lines.get(&id) else {
            return;
        };
        if self.is_cut {
            return;
        }
        if self.is_late == Some(at) {
            return self.on_the_way.push((other, there, bytes.to_vec()));
        }
        let passed = &mut self.all[other].screens.passed;
        let arrived = passed.get_mut(&there).expect("nobody else may read this");
        arrived.extend(bytes.chunks(MAX_TEXT).map(<[u8]>::to_vec));
    }

    /// From now on, nothing that leaves this computer in a session arrives at the other
    /// one, and nothing gets lost.
    pub(super) fn be_late(&mut self, at: usize) {
        self.is_late = Some(at);
    }

    /// Now all of it arrives, in its order.
    pub(super) fn arrive(&mut self) {
        self.is_late = None;
        for (other, there, bytes) in core::mem::take(&mut self.on_the_way) {
            if let Some(arrived) = self.all[other].screens.passed.get_mut(&there) {
                arrived.extend(bytes.chunks(MAX_TEXT).map(<[u8]>::to_vec));
            }
        }
        self.settle();
    }

    /// Both ends of this connection close.
    fn cut(&mut self, at: usize, id: u32) {
        if let Some((other, there)) = self.all[at].lines.remove(&id) {
            self.all[other].lines.remove(&there);
            self.closed(other, there);
            self.closed(at, id);
        }
    }

    fn closed(&mut self, at: usize, id: u32) {
        self.tell(at, Event::Connection(ConnectionEvent::Closed { id }));
    }

    /// The connection of the session breaks for the one that looks and for the other one.
    pub(super) fn break_session(&mut self, at: usize) {
        let (_, place) = self.all[at]
            .screens
            .with(Looker, Channel::Runs)
            .expect("somebody looks here");
        let view = &self.all[at].screens.views[&place.expect("a view")];
        let line = view.line.expect("it has a connection");
        self.cut(at, line);
        self.settle();
    }

    /// Both small cells go on until they wait for something. Returns whether there was
    /// anything to do.
    pub(super) fn run_small(&mut self, at: usize) -> bool {
        let mut is_new = self.run_remote(at);
        let places: Vec<_> = self.all[at].screens.views.keys().copied().collect();
        for place in places {
            is_new |= self.run_view(at, place);
        }
        is_new
    }

    /// One round of the display, in the order of `services/display/src/main.rs`. Returns
    /// whether somebody far away did something.
    pub(super) fn run_display(&mut self, at: usize) -> bool {
        let now = self.clock(at);
        self.all[at].screens.stage.serve_viewer(now);
        let mut is_new = self.tell_far(at);
        self.all[at].screens.stage.show_pointer();
        is_new |= self.tell_far(at);
        let screens = &self.all[at].screens;
        let input = screens.stage.input();
        let pointer = input.pointer_event();
        let has_pointer = input.pointer().is_some() || screens.told_pointer.is_some();
        if has_pointer && screens.told_pointer != Some(pointer) {
            self.tell_window(at, pointer);
        }
        if is_new {
            // It can have been several of them, and only now the chat draws.
            self.draw(at);
        }
        is_new
    }

    fn tell_far(&mut self, at: usize) -> bool {
        let now = self.clock(at);
        let mut is_new = false;
        while let Some(event) = self.all[at].screens.stage.next_far(now) {
            self.tell_window(at, event);
            is_new = true;
        }
        is_new
    }

    /// What a chat that hangs gets waits there for ever.
    fn tell_window(&mut self, at: usize, event: WindowEvent) {
        let one = &mut self.all[at];
        let stage = &mut one.screens.stage;
        match event {
            WindowEvent::Pointer { .. } => one.screens.told_pointer = Some(event),
            WindowEvent::Far {
                hand: Hand::Pointer { .. },
                ..
            } => one.screens.told_pointer = Some(stage.input().pointer_event()),
            WindowEvent::Far {
                hand: Hand::LetGo, ..
            } => one.screens.told_pointer = None,
            _ => {}
        }
        if one.hangs {
            return;
        }
        one.app.window(event);
        while let Some(WindowRequest::Took { count, missed }) = one.app.take_took() {
            stage.took(count, missed);
        }
    }

    fn run_remote(&mut self, at: usize) -> bool {
        let now = self.clock(at);
        let one = &mut self.all[at];
        let screens = &mut one.screens;
        let (Some(remote), Some(show)) = (&mut screens.remote, &screens.show) else {
            return false;
        };
        if one.remote_hangs || Rc::strong_count(show) < 2 {
            // Without the display, it waits for its end.
            return false;
        }
        let mut is_new = false;
        while let Some(event) = show.events.borrow_mut().pop_front() {
            remote.logic.show(event, now);
            is_new = true;
        }
        if remote.logic.can_hear()
            && let Some(id) = remote.line
        {
            let arrived = screens.passed.get_mut(&id).expect("it is its own");
            for bytes in arrived.drain(..) {
                remote.logic.arrived(&bytes, now);
                is_new = true;
            }
            if !one.lines.contains_key(&id) {
                remote.logic.line_is_gone(now);
            }
        }
        let copy = show.copy.borrow().clone();
        let read = |start: usize, line: &mut [u32]| {
            let copy = copy.as_ref().expect("the display has given it");
            copy.read(start, line);
        };
        while let Some(request) = remote.logic.next_request(now, read) {
            show.requests.borrow_mut().push_back(request);
            is_new = true;
        }
        let mut said = Vec::new();
        for count in 0.. {
            assert!(count < LONGEST, "it never waits");
            match remote.logic.next(now, read) {
                Next::Bytes(bytes) => said.push(bytes),
                Next::Again => {}
                Next::Nothing => break,
            }
        }
        let events: Vec<_> = core::iter::from_fn(|| remote.logic.next_event(false, now)).collect();
        let (line, is_over) = (remote.line, remote.logic.is_over());
        is_new |= !said.is_empty() || !events.is_empty();
        for bytes in said {
            self.send(at, line.expect("somebody has spoken"), &bytes);
        }
        self.small_says(at, Shown, events);
        if is_over {
            self.end_remote(at);
        }
        is_new
    }

    fn run_view(&mut self, at: usize, place: usize) -> bool {
        let now = self.clock(at);
        let one = &mut self.all[at];
        let screens = &mut one.screens;
        let Some(view) = screens.views.get_mut(&place) else {
            return false;
        };
        let View { looking, window } = &mut view.logic;
        let mut is_new = false;
        if view.channel == Channel::Gone && !looking.is_over() {
            looking.end(RemoteEnd::Fault, now);
        }
        if looking.can_hear()
            && let Some(id) = view.line
        {
            let arrived = screens.passed.get_mut(&id).expect("it is its own");
            for bytes in arrived.drain(..) {
                looking.arrived(&bytes, now);
                is_new = true;
            }
            if !one.lines.contains_key(&id) {
                looking.line_is_gone(now);
            }
        }
        looking.draw(window, now);
        let mut said = Vec::new();
        if view.line.is_some() {
            said.extend(core::iter::from_fn(|| looking.next_bytes(now)));
        }
        let messages: Vec<_> = core::iter::from_fn(|| looking.viewer.next_message()).collect();
        let events: Vec<_> = core::iter::from_fn(|| looking.next_event(false, now)).collect();
        if messages
            .iter()
            .any(|one| matches!(one, FromView::Drawn { .. }))
        {
            let memory = screens.memory.expect("the chat gave it").iter();
            let points = memory.zip(window.iter());
            points.for_each(|(to, from)| to.store(*from, Relaxed));
        }
        let line = view.line.filter(|_| looking.is_over());
        let own = view.line;
        if looking.is_over() {
            view.line = None;
        }
        is_new |= !said.is_empty() || !messages.is_empty() || !events.is_empty();
        for bytes in said {
            self.send(at, own.expect("it has one"), &bytes);
        }
        for message in messages {
            self.all[at].app.view_event(place, message);
            self.paint(at);
        }
        self.small_says(at, Looker, events);
        if let Some(line) = line {
            self.all[at].screens.passed.remove(&line);
            self.cut(at, line);
        }
        is_new
    }

    fn small_says(&mut self, at: usize, side: RemoteSide, events: Vec<SessionEvent>) {
        for event in events {
            if self.all[at].screens.with(side, Channel::Runs).is_some() {
                let now = self.clock(at);
                let effects = self.all[at].center.session(side, event, now);
                self.follow(at, effects);
            }
        }
    }

    /// The chat wants something from the cell of a view.
    pub(super) fn order(&mut self, at: usize, order: Order) {
        match order {
            Order::Open { place, kind } => {
                assert_eq!(kind, ViewKind::Remote);
                self.end_view(at, place);
                let view = SmallCell::new(View {
                    looking: Looking::new(random),
                    window: Vec::new(),
                });
                self.all[at].screens.views.insert(place, view);
                assert_eq!(session::look(&mut Manager(self, at), place), Ok(()));
            }
            Order::Close { place } => self.end_view(at, place),
            Order::Tell { place, message } => {
                let now = self.clock(at);
                let screens = &mut self.all[at].screens;
                let Some(view) = screens.views.get_mut(&place) else {
                    return;
                };
                if let ToView::Size { width, height } = message {
                    let memory = *screens.memory.get_or_insert_with(|| {
                        let points = (0..SIZE.0 * SIZE.1).map(|_| AtomicU32::new(0));
                        Box::leak(points.collect::<Vec<_>>().into_boxed_slice())
                    });
                    view.logic.window = vec![0; (width * height) as usize];
                    self.all[at].app.view_memory(place, memory);
                }
                let screens = &mut self.all[at].screens;
                let view = screens.views.get_mut(&place).expect("it is there");
                view.logic.looking.take(message, now);
            }
            Order::Camera { .. } => panic!("nobody opens a camera"),
        }
    }

    /// The chat draws, if somebody could look at it, as in `views/chat/src/main.rs`.
    pub(super) fn draw(&mut self, at: usize) {
        if self.all[at].screens.is_needed() {
            self.paint(at);
        }
    }

    fn paint(&mut self, at: usize) {
        let one = &mut self.all[at];
        if one.hangs {
            return;
        }
        let screens = &mut one.screens;
        let items = one.app.view();
        let area = damage(&screens.items, &items).intersection(screens.picture.whole());
        let (scene, area) = news(one.app.scene_now(), &mut screens.told, area);
        if !area.is_empty() {
            let picture = &mut screens.picture;
            picture.paint(&items, area, &mut one.app.fonts);
            for y in area.y..area.bottom() {
                let start = (y * picture.width + area.x) as usize;
                let line = &picture.pixels[start..][..area.width as usize];
                screens.window.write(start, line);
            }
            if let Some(scene) = scene {
                screens.stage.next_scene(scene);
            }
            screens.stage.show(Area {
                x: area.x as u32,
                y: area.y as u32,
                width: area.width as u32,
                height: area.height as u32,
            });
            one.app.window(WindowEvent::Shown);
        }
        screens.items = items;
    }

    /// A person presses this on a keyboard there, and the display hears it first.
    /// Returns whether that ended a session.
    pub(super) fn stop_with_keys(&mut self, at: usize) -> bool {
        let keys = [
            (keys::LEFT_CONTROL, true),
            (keys::ESCAPE, true),
            (keys::ESCAPE, false),
            (keys::LEFT_CONTROL, false),
        ];
        self.input(
            at,
            keys.map(|(usage, pressed)| InputEvent::Key { usage, pressed }),
        )
    }

    /// The same with a click, at this point of the screen there.
    pub(super) fn click(&mut self, at: usize, (x, y): (u32, u32)) -> bool {
        // The chat has drawn what the person clicks at.
        self.draw(at);
        let button = |pressed| InputEvent::Button { button: 0, pressed };
        self.input(at, [position(x, y), button(true), button(false)])
    }

    fn input(&mut self, at: usize, events: impl IntoIterator<Item = InputEvent>) -> bool {
        let mut has_stopped = false;
        for event in events {
            let now = self.clock(at);
            let one = &mut self.all[at];
            for done in one.screens.stage.event(1, event, now) {
                self.tell_far(at);
                match done {
                    Done::Window(event) => self.tell_window(at, event),
                    Done::Stopped => {
                        has_stopped = true;
                        session::stop(&mut Manager(self, at));
                    }
                }
            }
        }
        self.settle();
        has_stopped
    }

    /// The mouse is at this point of the screen here, and its button is up or down.
    pub(super) fn point(&mut self, at: usize, (x, y): (u32, u32), pressed: bool) {
        self.draw(at);
        let button = InputEvent::Button { button: 0, pressed };
        let has_stopped = self.input(at, [position(x, y), button]);
        assert!(!has_stopped, "nobody wanted to stop it");
    }

    /// A key of the keyboard here, pressed and up again.
    pub(super) fn real_key(&mut self, at: usize, usage: u8) {
        let key = |pressed| InputEvent::Key { usage, pressed };
        self.input(at, [key(true), key(false)]);
    }

    pub(super) fn wheel(&mut self, at: usize, steps: i8) {
        self.input(at, [InputEvent::Wheel(steps)]);
    }

    /// Where a point of the other screen is in the view that shows all of it, on the screen
    /// here.
    pub(super) fn in_view(&self, at: usize, (x, y): (u32, u32)) -> (u32, u32) {
        let area = self.all[at].app.open.last().expect("a view").content.area;
        let screen = (SIZE.0 as usize, SIZE.1 as usize);
        let (left, top, width, height) = place(screen, (area.width as usize, area.height as usize));
        let along =
            |point: u32, all: usize, room: usize| (point as usize * 2 + 1) * room / (2 * all);
        let x = area.x as usize + left + along(x, screen.0, width);
        let y = area.y as usize + top + along(y, screen.1, height);
        (x as u32, y as u32)
    }

    /// The points that are on the screen here.
    pub(super) fn picture(&self, at: usize) -> &Picture {
        &self.all[at].screens.picture
    }

    /// Whether the frame is on the screen there.
    pub(super) fn is_shared(&self, at: usize) -> bool {
        self.all[at].screens.stage.is_shared()
    }

    /// The points of the other screen that the view here shows, and what they are there.
    /// Only in real size, and from the upper left corner on.
    fn both_pictures(&mut self, at: usize, other: usize) -> [Vec<u32>; 2] {
        let area = self.all[at].app.open.last().expect("a view").content.area;
        assert!(area.width == SIZE.0 as i32 && area.height > SIZE.1 as i32 / 2);
        let part = |home: &Home, at: usize, top: i32| {
            let picture = &home.all[at].screens.picture;
            let row = |y: i32| (y * picture.width) as usize;
            picture.pixels[row(top)..row(top + area.height)].to_vec()
        };
        [part(self, at, area.y), part(self, other, 0)]
    }

    #[track_caller]
    pub(super) fn assert_same_picture(&mut self, at: usize, other: usize) {
        self.draw(at);
        self.draw(other);
        self.settle();
        let [here, there] = self.both_pictures(at, other);
        let wrong = here.iter().zip(&there).filter(|(one, two)| one != two);
        let wrong = wrong.count();
        assert_eq!(wrong, 0, "points of {} are different", here.len());
        let first = here[0];
        assert!(
            here.iter().any(|point| *point != first),
            "it shows something"
        );
    }

    /// Whether the view here still has the picture of the other computer.
    pub(super) fn is_same_picture(&mut self, at: usize, other: usize) -> bool {
        self.draw(at);
        self.draw(other);
        self.settle();
        let [here, there] = self.both_pictures(at, other);
        here == there
    }

    /// The view with the last picture may still be open.
    #[track_caller]
    pub(super) fn assert_quiet_looker(&self, at: usize) {
        let screens = &self.all[at].screens;
        let mut views = screens.views.values();
        assert!(views.all(|view| view.line.is_none() && view.channel == Channel::Gone));
        assert!(screens.passed.is_empty());
    }

    /// Nothing of a session is left there.
    #[track_caller]
    pub(super) fn assert_quiet(&self, at: usize) {
        let screens = &self.all[at].screens;
        assert!(screens.remote.is_none() && !screens.stage.is_shared());
        assert!(screens.views.is_empty() && screens.passed.is_empty());
    }
}
