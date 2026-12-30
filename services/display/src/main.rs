//! Shows the window of a program with the pointer on top and passes on what
//! keyboards and mice do.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{vec, vec::Vec};
use core::time::Duration;
use evolos_cell::{
    Handle,
    api::{Error, Rights},
    log, now, wait,
};
use evolos_display::{
    canvas::{Mapped, Points},
    input::SourceId,
    stage::{Done, Stage, Viewer},
};
use evolos_protocol::{
    FromManager, Hand, InputEvent, Link, MANAGER, ROUND, Screen, Service, ShowEvent, ShowRequest,
    ToManager, VERSION, What, WindowEvent, WindowRequest,
};

evolos_cell::main!(main, heap: 2 << 20);

type Window = Link<WindowEvent, WindowRequest>;
type Source = Link<WindowEvent, InputEvent>;

/// The copy of the window for the cell `remote`.
struct Copy {
    points: Mapped,
    memory: Handle,
}

impl Points for Copy {
    fn read(&self, start: usize, line: &mut [u32]) {
        self.points.read(start, line);
    }

    fn write(&mut self, start: usize, line: &[u32]) {
        self.points.write(start, line);
    }
}

/// New memory for a picture, which is black.
fn picture(points: usize) -> Result<Copy, Error> {
    let memory = Handle::memory(points as u64 * 4)?;
    let start = memory.map(true)?.cast();
    // SAFETY: The memory is that large, and this cell uses it only through this.
    let points = unsafe { Mapped::new(start, points) };
    Ok(Copy { points, memory })
}

/// The cell `remote`.
struct Remote {
    link: Link<ShowEvent, ShowRequest>,
    what: What,
}

impl Viewer for Remote {
    type Copy = Copy;

    fn make_copy(&self, points: usize) -> Option<Copy> {
        let copy = picture(points);
        copy.inspect_err(|error| log!("no memory for a copy: {error:?}"))
            .ok()
    }

    fn give(&mut self, copy: &Copy, screen: Screen) -> Result<(), Error> {
        let (width, height) = (screen.width, screen.height);
        let memory = copy.memory.duplicate(Rights::ALL)?;
        let event = ShowEvent::Screen { width, height };
        self.link.give(&event, memory, Rights::READ)
    }

    fn send(&mut self, event: &ShowEvent) -> Result<(), Error> {
        self.link.send(event)
    }

    fn flush(&mut self) -> Result<(), Error> {
        self.link.flush()
    }

    fn is_behind(&self) -> bool {
        self.link.is_behind()
    }

    fn receive(&mut self) -> Result<Option<ShowRequest>, Error> {
        if self.what == What::Operate {
            let message = self.link.receive()?;
            return Ok(message.map(|(request, _)| request));
        }
        // Whatever it says is dropped, without a line in the log for each.
        for _ in 0..ROUND {
            if self.link.handle().receive()?.is_none() {
                break;
            }
        }
        Ok(None)
    }
}

/// The screen, and the window that a program draws.
struct Shown {
    stage: Stage<Mapped, Remote>,
    window_memory: Handle,
}

impl Shown {
    fn new(screen: Screen, memory: &Handle) -> Result<Shown, Error> {
        let points = screen.stride as usize * screen.height as usize;
        assert!(memory.size()? >= points as u64 * 4);
        // SAFETY: The memory is that large, and only this cell knows the screen.
        let pixels = unsafe { Mapped::new(memory.map(true)?.cast(), points) };
        let window = picture(screen.width as usize * screen.height as usize)?;
        Ok(Shown {
            stage: Stage::new(screen, pixels, window.points),
            window_memory: window.memory,
        })
    }
}

struct Display {
    manager: Link<ToManager, FromManager>,
    sources: Vec<(SourceId, Source)>,
    next_source: SourceId,
    window: Option<Window>,
    shown: Option<Shown>,
    /// What the window knows.
    told_pointer: Option<WindowEvent>,
    told_devices: Option<WindowEvent>,
    /// At the end of the last round.
    was_shared: bool,
}

fn main() {
    let mut display = Display {
        manager: Link::new(Handle::given(MANAGER)),
        sources: Vec::new(),
        next_source: 1,
        window: None,
        shown: None,
        told_pointer: None,
        told_devices: None,
        was_shared: false,
    };
    loop {
        display.sleep();
        display.serve_manager();
        display.serve_drivers();
        display.serve_viewer();
        display.serve_window();
        display.show_state();
        display.log_the_end();
    }
}

impl Display {
    fn sleep(&self) {
        let stage = self.shown.as_ref().map(|shown| &shown.stage);
        let mut handles = vec![self.manager.handle()];
        handles.extend(self.sources.iter().map(|(_, link)| link.handle()));
        handles.extend(self.window.as_ref().map(Link::handle));
        let viewer = stage.and_then(Stage::viewer);
        handles.extend(viewer.map(|viewer| viewer.link.handle()));
        let repeat = stage.and_then(|stage| stage.input().next_repeat());
        let far = stage.and_then(|stage| stage.rest(now()));
        let repeat = repeat.map(|due| due.saturating_sub(now()));
        let mut limit = [repeat, far].into_iter().flatten().min();
        let is_behind = stage.is_some_and(Stage::is_behind);
        if is_behind || self.window.as_ref().is_some_and(Link::is_behind) {
            let soon = Duration::from_millis(10);
            limit = Some(limit.map_or(soon, |limit| limit.min(soon)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }

    fn serve_manager(&mut self) {
        while let Some((message, handle)) = self.manager.receive().expect("the manager is gone") {
            match (message, handle) {
                (FromManager::Screen(screen), Some(memory)) => {
                    let shown = Shown::new(screen, &memory).expect("memory for the screen");
                    log!("screen {} x {}", screen.width, screen.height);
                    self.shown = Some(shown);
                }
                (
                    FromManager::Connect {
                        service,
                        version: VERSION,
                    },
                    Some(channel),
                ) => match service {
                    Service::Input => {
                        self.sources.push((self.next_source, Link::new(channel)));
                        self.next_source += 1;
                    }
                    Service::Window => self.open_window(channel),
                    Service::Show => self.begin(channel, What::See),
                    Service::Operate => self.begin(channel, What::Operate),
                    _ => {}
                },
                (FromManager::Check(number), _) => {
                    let alive = ToManager::Alive(number);
                    self.manager.send(&alive).expect("the manager is gone");
                }
                _ => {}
            }
        }
    }

    fn open_window(&mut self, channel: Handle) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        shown.stage.window_is_gone();
        let mut window = Window::new(channel);
        let Screen { width, height, .. } = shown.stage.screen();
        let surface = WindowEvent::Surface { width, height };
        let opened = shown
            .window_memory
            .duplicate(Rights::ALL)
            .and_then(|memory| window.give(&surface, memory, Rights::READ.union(Rights::WRITE)));
        self.window = opened.is_ok().then_some(window);
        self.told_pointer = None;
        self.told_devices = None;
    }

    /// Another EvolOS of the unit may see this screen from now on, or operate this computer
    /// as well.
    fn begin(&mut self, channel: Handle, what: What) {
        let Some(shown) = &mut self.shown else {
            return;
        };
        let link = Link::new(channel);
        if shown.stage.begin(Remote { link, what }, what) {
            log!("shows this screen to others");
        } else {
            log!("cannot show this screen to others");
        }
    }

    fn serve_viewer(&mut self) {
        let Some(stage) = self.stage() else {
            return;
        };
        stage.serve_viewer(now());
    }

    /// What somebody did far away. It comes before everything that a person here does,
    /// because a button that was held far away has to be up before one here goes down.
    /// While the window is behind, all of it waits in the stage and nothing gets lost.
    fn tell_far(&mut self) {
        while self.window.as_ref().is_some_and(|it| !it.is_behind())
            && let Some(event) = self.stage().and_then(|stage| stage.next_far(now()))
        {
            self.tell(event);
        }
    }

    /// Whatever ended it: a person here, the cell `remote`, or a message to it that
    /// failed.
    fn log_the_end(&mut self) {
        let is_shared = self.stage().is_some_and(|stage| stage.is_shared());
        if core::mem::replace(&mut self.was_shared, is_shared) && !is_shared {
            log!("shows this screen to nobody any more");
        }
    }

    fn serve_drivers(&mut self) {
        if self.shown.is_none() {
            return;
        }
        let mut sources = core::mem::take(&mut self.sources);
        sources.retain_mut(|(id, link)| self.serve_driver(*id, link));
        self.sources = sources;
        let repeated = self.stage().and_then(|stage| stage.repeat(now()));
        repeated.into_iter().for_each(|done| self.pass_on(done));
    }

    fn stage(&mut self) -> Option<&mut Stage<Mapped, Remote>> {
        self.shown.as_mut().map(|shown| &mut shown.stage)
    }

    fn pass_on(&mut self, done: Done) {
        self.tell_far();
        match done {
            Done::Window(event) => self.tell(event),
            Done::Stopped => {
                log!("a person stopped it here");
                let stop = ToManager::StopRemote;
                self.manager.send(&stop).expect("the manager is gone");
            }
        }
    }

    /// Returns whether the driver is still there.
    fn serve_driver(&mut self, id: SourceId, link: &mut Source) -> bool {
        for _ in 0..ROUND {
            let Some(stage) = self.stage() else {
                return true;
            };
            let all = match link.receive() {
                Ok(Some((event, _))) => stage.event(id, event, now()),
                Ok(None) => return true,
                Err(_) => {
                    stage.remove(id);
                    return false;
                }
            };
            all.into_iter().for_each(|done| self.pass_on(done));
        }
        true
    }

    fn serve_window(&mut self) {
        let (Some(window), Some(Shown { stage, .. })) = (&mut self.window, &mut self.shown) else {
            return;
        };
        // One in each round is enough, because the next one waits for `Shown`.
        let open = match window.flush().and_then(|()| window.receive()) {
            Ok(Some((WindowRequest::Damage(area), _))) => {
                stage.show(area);
                window.send(&WindowEvent::Shown).is_ok()
            }
            Ok(Some((WindowRequest::Scene(scene), _))) => {
                stage.next_scene(scene);
                true
            }
            Ok(Some((WindowRequest::Took { count, missed }, _))) => {
                stage.took(count, missed);
                true
            }
            Ok(None) => true,
            Err(_) => false,
        };
        if !open {
            stage.window_is_gone();
            self.window = None;
        }
    }

    /// Tells only the last state, however often it changed. By now the window may have
    /// answered, so the next thing from far away goes first.
    fn show_state(&mut self) {
        self.tell_far();
        let Some(stage) = self.stage() else {
            return;
        };
        stage.show_pointer();
        // The viewer can turn out to be gone only now, and then a button has to go up.
        self.tell_far();
        let Some(stage) = self.stage() else {
            return;
        };
        let (pointer, devices) = (stage.input().pointer_event(), stage.input().devices());
        let has_pointer = stage.input().pointer().is_some() || self.told_pointer.is_some();
        if self.told_devices != Some(devices) {
            self.tell(devices);
        }
        if has_pointer && self.told_pointer != Some(pointer) {
            self.tell(pointer);
        }
    }

    /// A window that is behind misses keys and clicks. It learns the state of
    /// the pointer and the devices as soon as it reads again.
    fn tell(&mut self, event: WindowEvent) {
        let Some(window) = &mut self.window else {
            return;
        };
        if window.is_behind() {
            return;
        }
        if window.send(&event).is_err() {
            self.window = None;
            if let Some(stage) = self.stage() {
                stage.window_is_gone();
            }
            return;
        }
        match event {
            WindowEvent::Pointer { .. } => self.told_pointer = Some(event),
            WindowEvent::Devices { .. } => self.told_devices = Some(event),
            // The pointer is there now, and no button here is down. Said as an ordinary
            // event, that would end the click of the person far away.
            WindowEvent::Far {
                hand: Hand::Pointer { .. },
                ..
            } => self.told_pointer = self.stage().map(|stage| stage.input().pointer_event()),
            // The window learns anew what the mouse here does.
            WindowEvent::Far {
                hand: Hand::LetGo, ..
            } => self.told_pointer = None,
            _ => {}
        }
    }
}
