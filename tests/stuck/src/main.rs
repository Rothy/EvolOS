//! Takes the place of the chat in a boot test and hangs after every start. The
//! first time, it works for long before, as a chat may do. Each start has a color
//! of its own, so the test sees that there is a new picture.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::{hint::spin_loop, time::Duration};
use evolos_cell::{Handle, log, now, wait};
use evolos_protocol::{
    Area, FromManager, Link, MANAGER, Service, ToManager, VERSION, WindowEvent, WindowRequest,
};

evolos_cell::main!(main, heap: 1 << 20);

const NAME: &str = "chat";
/// The test knows them too.
const COLORS: [u32; 4] = [0x20_8040, 0x20_40A0, 0x90_30A0, 0xA0_6020];
/// Nobody may end a cell for this.
const WORK: Duration = Duration::from_secs(20);

struct Stuck {
    manager: Link<ToManager, FromManager>,
    window: Option<Link<WindowRequest, WindowEvent>>,
    /// How often the manager started it again.
    restarts: Option<u32>,
    answers: u32,
    is_shown: bool,
}

fn main() {
    let mut stuck = Stuck {
        manager: Link::new(Handle::given(MANAGER)),
        window: None,
        restarts: None,
        answers: 0,
        is_shown: false,
    };
    stuck.go_on_until(|it| it.is_shown);
    if stuck.restarts == Some(0) {
        stuck.go_on_until(|it| it.answers > 1);
        log!("stuck: works for {} seconds", WORK.as_secs());
        work(WORK);
        let before = stuck.answers;
        stuck.go_on_until(|it| it.answers > before);
        log!("stuck: answers after its work");
    }
    log!("stuck: hangs from now on");
    work(Duration::MAX);
}

/// Hears nobody.
fn work(time: Duration) {
    let start = now();
    while now() - start < time {
        spin_loop();
    }
}

impl Stuck {
    fn go_on_until(&mut self, is_enough: impl Fn(&Stuck) -> bool) {
        while !is_enough(self) {
            self.serve_manager();
            self.serve_window();
            let mut handles = Vec::from([self.manager.handle()]);
            handles.extend(self.window.as_ref().map(Link::handle));
            wait(&handles, None).expect("there is always something to wait for");
        }
    }

    fn serve_manager(&mut self) {
        while let Some((message, channel)) = self.manager.receive().expect("the manager is gone") {
            match (message, channel) {
                (FromManager::Check(number), _) => {
                    let alive = ToManager::Alive(number);
                    self.manager.send(&alive).expect("the manager is gone");
                    self.answers += 1;
                }
                (FromManager::Cell { cell, .. }, _) if cell.name == NAME => {
                    self.restarts = Some(cell.restarts);
                }
                (
                    FromManager::Connect {
                        service: Service::Window,
                        version: VERSION,
                    },
                    Some(channel),
                ) => self.window = Some(Link::new(channel)),
                _ => {}
            }
        }
    }

    /// Everything that it may use comes before the window, also its own state.
    fn serve_window(&mut self) {
        let Some(window) = &mut self.window else {
            return;
        };
        while let Ok(Some((event, memory))) = window.receive() {
            match (event, memory) {
                (WindowEvent::Surface { width, height }, Some(memory)) => {
                    let restarts = self.restarts.expect("the manager names all cells first");
                    let color = COLORS[COLORS.len().min(restarts as usize + 1) - 1];
                    let count = width as usize * height as usize;
                    let surface = memory.map(true).expect("memory of the window");
                    // SAFETY: The memory has room for all of them, and the display
                    // only reads it.
                    unsafe {
                        core::slice::from_raw_parts_mut(surface.cast::<u32>(), count).fill(color);
                    }
                    let (x, y) = (0, 0);
                    let area = Area {
                        x,
                        y,
                        width,
                        height,
                    };
                    let damage = WindowRequest::Damage(area);
                    window.send(&damage).expect("the display is gone");
                }
                (WindowEvent::Shown, _) => self.is_shown = true,
                _ => {}
            }
        }
    }
}
