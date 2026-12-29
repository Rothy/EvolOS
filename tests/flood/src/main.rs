//! Takes the place of the chat in a boot test. It asks the manager for much and
//! never reads the answers, so more of them wait than fit. When the manager gives
//! it up, it reads again, as a chat may do that only was very slow.
#![no_std]
#![no_main]

extern crate alloc;

use evolos_cell::{Handle, log, wait};
use evolos_protocol::{FromManager, Link, MANAGER, ToManager, ViewKind};

evolos_cell::main!(main, heap: 1 << 20);

const NAME: &str = "chat";
/// The manager answers each with two messages, and fewer than 300 can wait.
const WISHES: u32 = 400;
/// So often the manager starts it again before it gives it up.
const MOST: u32 = 3;

fn main() {
    let mut manager: Link<ToManager, FromManager> = Link::new(Handle::given(MANAGER));
    let restarts = loop {
        match manager.receive().expect("the manager is gone") {
            Some((FromManager::Cell { cell, .. }, _)) if cell.name == NAME => break cell.restarts,
            Some(_) => {}
            None => {
                wait(&[manager.handle()], None).expect("the manager says something");
            }
        }
    };
    log!("flood: start {restarts}");
    for _ in 0..WISHES {
        // Without a channel, there is no view, only the news that it failed.
        let wish = ToManager::OpenView {
            place: 0,
            kind: ViewKind::Made,
        };
        while manager.send(&wish).is_err() {}
    }
    while manager.is_behind() {
        manager.flush().expect("the manager is gone");
    }
    log!("flood: all wishes are out");
    if restarts == MOST {
        while manager.receive().expect("the manager is gone").is_some() {}
        log!("flood: reads again");
        manager
            .send(&ToManager::Alive(0))
            .expect("the manager is gone");
    }
    loop {
        // Not even the news that something is there to read.
        core::hint::spin_loop();
    }
}
