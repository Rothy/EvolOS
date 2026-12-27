//! Driver for NVMe disks. It writes only to a disk that the manager opened.
#![no_std]
#![no_main]

extern crate alloc;

mod links;

use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, Registers, Shared, log, now, sleep, wait};
use evolos_nvme::controller::{Controller, Fault};
use evolos_protocol::{FromManager, Link, MANAGER, Service, ToManager, VERSION};
use links::Links;

evolos_cell::main!(main, heap: 2 << 20);

const RETRY: Duration = Duration::from_millis(10);

fn main() {
    let mut manager = Link::<ToManager, FromManager>::new(Handle::given(MANAGER));
    let mut dma = None;
    // Started one after the other, so that a slow one does not delay the others.
    let mut found = VecDeque::new();
    let mut links = Links::default();
    loop {
        while let Some((message, handle)) = manager.receive().expect("the manager is gone") {
            match (message, handle) {
                (FromManager::PciDevice { vendor, device }, Some(memory)) => {
                    let device = format!("NVMe disk {vendor:04x}:{device:04x}:");
                    let registers: Registers<'static> = Registers::map(&memory).expect("registers");
                    let bytes = memory.size().expect("registers") as usize;
                    found.push_back((device, registers, bytes));
                }
                (FromManager::Dma, Some(authority)) => dma = Some(authority),
                (FromManager::SwitchOff, _) => {
                    for device in links.switch_off() {
                        log!("{device} is still busy");
                    }
                    log!("the power may go");
                    return;
                }
                (
                    FromManager::Connect {
                        service: Service::Blocks,
                        version: VERSION,
                    },
                    Some(channel),
                ) => links.connect(channel),
                (FromManager::OpenDisk(chosen), Some(channel)) => links.open(&chosen, channel),
                _ => {}
            }
        }
        if let Some(dma) = &dma
            && let Some((device, registers, bytes)) = found.pop_front()
        {
            let memory = [(); _].map(|()| Shared::new(dma, 1).expect("memory"));
            let pause = |time| {
                sleep(time);
                now()
            };
            let problem = match Controller::start(registers, bytes, memory, pause) {
                Ok((controller, about)) => {
                    log!("{device} {} disks", about.disks.len());
                    let _ = manager.send(&ToManager::NeedsNotice);
                    let has_others = about.has_others;
                    links.add(device.clone(), controller, about);
                    has_others.then(|| "has unusual disks".into())
                }
                Err(Fault::Stopped(reason)) => Some(reason),
                Err(Fault::Refused(status)) => Some(format!("fails with {status:03x}")),
            };
            if let Some(problem) = problem {
                tell(&mut manager, format!("{device} {problem}"));
            }
        }
        for loss in links.answer() {
            tell(&mut manager, loss.reason);
        }
        let _ = manager.flush();
        let is_behind = links.flush() | manager.is_behind();
        let mut handles = Vec::from([manager.handle()]);
        handles.extend(links.handles());
        let limit = if dma.is_some() && !found.is_empty() {
            Some(Duration::ZERO)
        } else {
            is_behind.then_some(RETRY)
        };
        let _ = wait(&handles, limit);
    }
}

/// The driver goes on without the manager knowing.
fn tell(manager: &mut Link<ToManager, FromManager>, problem: String) {
    log!("{problem}");
    let _ = manager.send(&ToManager::Problem(problem));
}
