//! Driver for keyboards, mice, disks and serial ports at xHCI controllers.
#![no_std]
#![no_main]

extern crate alloc;

mod controller;
mod links;
mod ring;

use alloc::vec::Vec;
use controller::Controller;
use core::time::Duration;
use evolos_cell::{log, wait};
use evolos_protocol::{BlockEvent, FromManager, ROUND, SerialRequest};
use evolos_usb::hid;
use links::Links;

evolos_cell::main!(main, heap: 4 << 20);

const POLL: Duration = Duration::from_millis(4);

fn main() {
    let mut driver = Links::default();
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
    let mut controllers: Vec<Controller> = (1..)
        .zip(&found)
        .filter_map(
            |(number, registers)| match Controller::new(number, registers, &dma) {
                Ok(controller) => Some(controller),
                Err(reason) => {
                    log!("a controller {reason}");
                    None
                }
            },
        )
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
        if let Some((connection, request)) = driver.next_request() {
            let mut places = controllers.iter().enumerate();
            let place = places.find_map(|(index, it)| Some((index, it.slot_for(&request)?)));
            let answer = place.and_then(|(index, slot)| {
                controllers.swap(0, index);
                let (owner, others) = controllers.split_first_mut()?;
                Some(owner.lend(&mut driver, others, slot, &request))
            });
            driver.answer(connection, &answer.unwrap_or(BlockEvent::Failed));
        }
        for _ in 0..ROUND {
            let Some((connection, request)) = driver.next_for_port() else {
                break;
            };
            let (SerialRequest::Open { port, .. }
            | SerialRequest::Write { port, .. }
            | SerialRequest::SetLines { port, .. }
            | SerialRequest::Close { port }) = request;
            let mut places = controllers.iter_mut();
            // Its owner knows from `Gone` if there is none any more.
            if let Some((controller, place)) =
                places.find_map(|it| it.place_of(port).map(|place| (it, place)))
            {
                controller.serve_port(&mut driver, connection, place, request);
            }
        }
        // Only one in each round, because the keyboard waits meanwhile.
        if let Some((connection, place)) = driver.next_loan() {
            for controller in &mut controllers {
                controller.end_loan(&mut driver, &place);
            }
            let mut all = controllers.iter_mut();
            all.any(|it| it.lend_device(&mut driver, &dma, connection, &place));
        }
        for controller in &mut controllers {
            controller.check_serial(&mut driver);
            controller.serve_loans(&mut driver, &dma);
        }
        let lent: Vec<u32> = controllers.iter().flat_map(Controller::loans).collect();
        driver.keep_drivers(&lent);
        let has = |kind: fn(&hid::Device) -> bool| {
            controllers.iter().flat_map(Controller::inputs).any(kind)
        };
        let (keyboard, mouse) = (has(hid::Device::is_keyboard), has(hid::Device::is_mouse));
        driver.set_devices(keyboard, mouse);
        driver.flush();
        driver.wait(POLL);
    }
}
