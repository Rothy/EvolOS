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
    compose::{draw_pointer, pointer_area, swap_colors},
    input::{Input, SourceId},
};
use evolos_protocol::{
    Area, FromManager, InputEvent, Link, MANAGER, ROUND, Screen, Service, ToManager, VERSION,
    WindowEvent, WindowRequest,
};

evolos_cell::main!(main, heap: 2 << 20);

/// Shown until the first program draws something.
const BACKGROUND: u32 = 0x0F_1F1E;

type Window = Link<WindowEvent, WindowRequest>;
type Source = Link<WindowEvent, InputEvent>;

struct Canvas {
    screen: Screen,
    pixels: *mut u32,
    surface: *mut u32,
    surface_memory: Handle,
    line: Vec<u32>,
}

impl Canvas {
    fn new(screen: Screen, memory: &Handle) -> Result<Canvas, Error> {
        let needed = u64::from(screen.stride) * u64::from(screen.height) * 4;
        assert!(memory.size()? >= needed);
        let count = screen.width as usize * screen.height as usize;
        let surface_memory = Handle::memory(count as u64 * 4)?;
        let surface = surface_memory.map(true)?.cast::<u32>();
        // SAFETY: Nobody else knows the memory yet.
        unsafe { core::slice::from_raw_parts_mut(surface, count) }.fill(BACKGROUND);
        Ok(Canvas {
            screen,
            pixels: memory.map(true)?.cast(),
            surface,
            surface_memory,
            line: vec![0; screen.width as usize],
        })
    }

    fn whole(&self) -> Area {
        Area {
            x: 0,
            y: 0,
            width: self.screen.width,
            height: self.screen.height,
        }
    }

    /// Copies a part of the window to the screen.
    fn show(&mut self, area: Area, pointer: Option<(u32, u32)>) {
        let area = area.intersection(self.whole());
        let line = &mut self.line[..area.width as usize];
        for y in area.y..area.bottom() {
            let place = |stride: u32| y as usize * stride as usize + area.x as usize;
            // SAFETY: The area lies inside of both. The program may draw at the
            // same time, which only affects what is visible.
            unsafe {
                let source = self.surface.add(place(self.screen.width));
                core::ptr::copy(source, line.as_mut_ptr(), line.len());
            }
            if let Some(pointer) = pointer {
                draw_pointer(pointer, area.x, y, line);
            }
            if !self.screen.blue_first {
                swap_colors(line);
            }
            // SAFETY: As above. Only this cell knows the screen.
            unsafe {
                let target = self.pixels.add(place(self.screen.stride));
                core::ptr::copy_nonoverlapping(line.as_ptr(), target, line.len());
            }
        }
    }
}

struct Display {
    manager: Link<ToManager, FromManager>,
    sources: Vec<(SourceId, Source)>,
    next_source: SourceId,
    window: Option<Window>,
    canvas: Option<Canvas>,
    input: Input,
    shown_pointer: Option<(u32, u32)>,
    /// What the window knows.
    told_pointer: Option<WindowEvent>,
    told_devices: Option<WindowEvent>,
}

fn main() {
    let mut display = Display {
        manager: Link::new(Handle::given(MANAGER)),
        sources: Vec::new(),
        next_source: 1,
        window: None,
        canvas: None,
        input: Input::default(),
        shown_pointer: None,
        told_pointer: None,
        told_devices: None,
    };
    loop {
        display.sleep();
        display.serve_manager();
        display.serve_drivers();
        if let Some(event) = display.input.repeat(now()) {
            display.tell(event);
        }
        display.serve_window();
        display.show_state();
    }
}

impl Display {
    fn sleep(&self) {
        let mut handles = vec![self.manager.handle()];
        handles.extend(self.sources.iter().map(|(_, link)| link.handle()));
        handles.extend(self.window.as_ref().map(Link::handle));
        let mut limit = self
            .input
            .next_repeat()
            .map(|due| due.saturating_sub(now()));
        if self.window.as_ref().is_some_and(Link::is_behind) {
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
                    let mut canvas = Canvas::new(screen, &memory).expect("memory for the screen");
                    canvas.show(canvas.whole(), None);
                    log!("screen {} x {}", screen.width, screen.height);
                    self.canvas = Some(canvas);
                    self.input = Input::new(screen.width, screen.height);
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
        let Some(canvas) = &self.canvas else {
            return;
        };
        let mut window = Window::new(channel);
        let surface = WindowEvent::Surface {
            width: canvas.screen.width,
            height: canvas.screen.height,
        };
        let opened = canvas
            .surface_memory
            .duplicate(Rights::ALL)
            .and_then(|memory| window.give(&surface, memory, Rights::READ.union(Rights::WRITE)));
        self.window = opened.is_ok().then_some(window);
        self.told_pointer = None;
        self.told_devices = None;
    }

    fn serve_drivers(&mut self) {
        if self.canvas.is_none() {
            return;
        }
        let mut sources = core::mem::take(&mut self.sources);
        sources.retain_mut(|(id, link)| self.serve_driver(*id, link));
        self.sources = sources;
    }

    /// Returns whether the driver is still there.
    fn serve_driver(&mut self, id: SourceId, link: &mut Source) -> bool {
        for _ in 0..ROUND {
            let events = match link.receive() {
                Ok(Some((event, _))) => self.input.event(id, event, now()),
                Ok(None) => return true,
                Err(_) => {
                    self.input.remove(id);
                    return false;
                }
            };
            events.into_iter().for_each(|event| self.tell(event));
        }
        true
    }

    fn serve_window(&mut self) {
        let (Some(window), Some(canvas)) = (&mut self.window, &mut self.canvas) else {
            return;
        };
        // One in each round is enough, because the next one waits for `Shown`.
        let open = match window.flush().and_then(|()| window.receive()) {
            Ok(Some((WindowRequest::Damage(area), _))) => {
                canvas.show(area, self.shown_pointer);
                window.send(&WindowEvent::Shown).is_ok()
            }
            // Nobody else sees the window yet.
            Ok(Some((WindowRequest::Scene(_), _))) => true,
            Ok(None) => true,
            Err(_) => false,
        };
        if !open {
            self.window = None;
        }
    }

    /// Tells only the last state, however often it changed.
    fn show_state(&mut self) {
        let pointer = self.input.pointer();
        if pointer != self.shown_pointer
            && let Some(canvas) = &mut self.canvas
        {
            for place in [self.shown_pointer, pointer].into_iter().flatten() {
                canvas.show(pointer_area(place), pointer);
            }
            self.shown_pointer = pointer;
        }
        if self.told_devices != Some(self.input.devices()) {
            self.tell(self.input.devices());
        }
        let has_pointer = pointer.is_some() || self.told_pointer.is_some();
        if has_pointer && self.told_pointer != Some(self.input.pointer_event()) {
            self.tell(self.input.pointer_event());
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
        match (window.send(&event), event) {
            (Err(_), _) => self.window = None,
            (Ok(()), WindowEvent::Pointer { .. }) => self.told_pointer = Some(event),
            (Ok(()), WindowEvent::Devices { .. }) => self.told_devices = Some(event),
            _ => {}
        }
    }
}
