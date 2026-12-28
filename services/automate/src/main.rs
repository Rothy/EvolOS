//! One list of things for automations. It holds no key and no address, and
//! reaches a device only by asking the cell `devices`.
#![no_std]
#![no_main]

extern crate alloc;

use evolos_cell::{Handle, wait};
use evolos_protocol::{FromManager, Link, MANAGER, ToManager};

evolos_cell::main!(main, heap: 8 << 20);

fn main() {
    let mut manager: Link<ToManager, FromManager> = Link::new(Handle::given(MANAGER));
    loop {
        while manager.receive().expect("the manager is gone").is_some() {}
        wait(&[manager.handle()], None).expect("cannot wait");
    }
}
