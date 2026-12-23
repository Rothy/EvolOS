//! Driver for keyboards and mice at xHCI controllers.
#![no_std]
#![no_main]

extern crate alloc;

mod controller;
mod ring;

use alloc::vec::Vec;
use controller::Controller;
use core::time::Duration;
use evolos_cell::{log, sleep, wait};
use evolos_protocol::{FromManager, InputDriver};
use evolos_usb::hid;

evolos_cell::main!(main, heap: 4 << 20);

const POLL: Duration = Duration::from_millis(4);

fn main() {
    let mut driver = InputDriver::default();
    let mut found = Vec::new();
    let dma = loop {
        match driver.next_grant() {
            Some((FromManager::PciDevice { .. }, Some(registers))) => found.push(registers),
            Some((FromManager::Dma, Some(dma))) => break dma,
            Some(_) => {}
            None => {
                let _ = wait(&[driver.handle()], None);
            }
        }
    };
    if found.is_empty() {
        return;
    }
    let mut controllers: Vec<Controller> = found
        .iter()
        .filter_map(|registers| match Controller::new(registers, &dma) {
            Ok(controller) => Some(controller),
            Err(reason) => {
                log!("a controller {reason}");
                None
            }
        })
        .collect();
    assert!(!controllers.is_empty(), "no controller works");
    loop {
        while driver.next_grant().is_some() {}
        let works = |controller: &Controller| !controller.has_stopped();
        assert!(controllers.iter().any(works), "no controller works");
        for controller in &mut controllers {
            controller.serve(&mut driver);
            controller.check_ports(&mut driver);
        }
        let has = |kind: fn(&hid::Device) -> bool| {
            controllers.iter().flat_map(Controller::inputs).any(kind)
        };
        let (keyboard, mouse) = (has(hid::Device::is_keyboard), has(hid::Device::is_mouse));
        driver.set_devices(keyboard, mouse);
        driver.flush();
        sleep(POLL);
    }
}
