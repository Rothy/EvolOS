//! One cell for each driver that is a program. It gets the program and the
//! rights to its device from the manager.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{rc::Rc, string::String, vec::Vec};
use core::{cell::RefCell, time::Duration};
use evolos_cell::{DeviceMemory, Handle, Memory, Registers, Shared, exit, log, now, sleep, wait};
use evolos_driver::{Area, Driver, Outside, Port, Rights};
use evolos_protocol::{FromManager, InputDriver, InputEvent, Service};

// The values of a program need 6 MiB at most.
evolos_cell::main!(main, heap: 11 << 20);

#[derive(Default)]
struct Device {
    service: InputDriver,
    data: Option<Handle>,
    command: Option<Handle>,
    registers: Option<Registers<'static>>,
    dma: Option<Handle>,
    memory: Vec<Shared>,
}

fn read(memory: &impl Memory, offset: usize, bytes: u8) -> u32 {
    match bytes {
        1 => memory.read::<u8>(offset).into(),
        2 => memory.read::<u16>(offset).into(),
        _ => memory.read(offset),
    }
}

fn write(memory: &impl Memory, offset: usize, bytes: u8, value: u32) {
    match bytes {
        1 => memory.write(offset, value as u8),
        2 => memory.write(offset, value as u16),
        _ => memory.write(offset, value),
    }
}

impl Device {
    /// Takes what the manager gives. The program comes last.
    fn receive(&mut self) -> (String, Vec<Service>) {
        loop {
            match self.service.next_grant() {
                Some((FromManager::KeyboardData, port)) => self.data = port,
                Some((FromManager::KeyboardCommand, port)) => self.command = port,
                Some((FromManager::PciDevice { .. }, Some(memory))) if self.registers.is_none() => {
                    self.registers = Registers::map(&memory).ok();
                }
                Some((FromManager::Dma, authority)) => self.dma = authority,
                Some((FromManager::Program { provides }, Some(text))) => {
                    let text = evolos_cell::text(&text).expect("the program");
                    return (text, provides);
                }
                Some(_) => {}
                None => {
                    let _ = wait(&[self.service.handle()], None);
                }
            }
        }
    }

    fn port(&self, port: Port) -> &Handle {
        let handle = match port {
            Port::Data => &self.data,
            Port::Command => &self.command,
        };
        handle.as_ref().expect("part of the rights")
    }
}

impl Outside for Device {
    fn now(&self) -> Duration {
        now()
    }

    fn wait(&mut self, time: Duration) {
        sleep(time);
    }

    fn log(&mut self, text: &str) {
        log!("{text}");
    }

    fn read_port(&mut self, port: Port) -> u8 {
        self.port(port).port_read(0, 1).unwrap_or(0xFF) as u8
    }

    fn write_port(&mut self, port: Port, value: u8) {
        let _ = self.port(port).port_write(0, 1, value.into());
    }

    fn read(&mut self, area: Area, offset: usize, bytes: u8) -> u32 {
        match (area, &self.registers) {
            (Area::Memory(block), _) => read(&self.memory[block], offset, bytes),
            (Area::Registers, Some(registers)) => read(registers, offset, bytes),
            (Area::Registers, None) => u32::MAX,
        }
    }

    fn write(&mut self, area: Area, offset: usize, bytes: u8, value: u32) {
        match (area, &self.registers) {
            (Area::Memory(block), _) => write(&self.memory[block], offset, bytes, value),
            (Area::Registers, Some(registers)) => write(registers, offset, bytes, value),
            (Area::Registers, None) => {}
        }
    }

    fn take(&mut self, pages: usize) -> Option<u64> {
        let memory = Shared::new(self.dma.as_ref()?, pages).ok()?;
        self.memory.push(memory);
        Some(memory.bus())
    }

    fn send(&mut self, event: InputEvent) {
        match event {
            InputEvent::Devices { keyboard, mouse } => self.service.set_devices(keyboard, mouse),
            event => self.service.send(event),
        }
    }
}

fn main() {
    let mut device = Device::default();
    let (program, provides) = device.receive();
    let rights = Rights {
        ports: device.data.is_some() && device.command.is_some(),
        registers: device.registers.as_ref().map(Registers::bytes),
        memory: device.dma.is_some(),
        input: provides.contains(&Service::Input),
    };
    if let Err(error) = run(&program, rights, device) {
        log!("the program failed: {error}");
        exit(1);
    }
}

/// Returns if there is no device.
fn run(program: &str, rights: Rights, device: Device) -> Result<(), String> {
    let device = Rc::new(RefCell::new(device));
    // The memory for the text is rounded up.
    let program = program.trim_end_matches('\0');
    let mut driver = Driver::new(program, rights, device.clone())?;
    if !driver.start()? {
        return Ok(());
    }
    loop {
        while device.borrow_mut().service.next_grant().is_some() {}
        let rest = driver.round()?;
        device.borrow_mut().service.flush();
        sleep(rest);
    }
}
