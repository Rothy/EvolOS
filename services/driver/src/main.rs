//! One cell for each driver that is a program. It gets the program and the
//! rights to its device from the manager.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{rc::Rc, string::String, vec::Vec};
use core::{cell::RefCell, time::Duration};
use evolos_cell::{DeviceMemory, Handle, Memory, Registers, Shared, exit, log, now, sleep, wait};
use evolos_driver::{Area, Card, Driver, Outside, Port, Rights};
use evolos_protocol::{
    CardLink, DeviceIds, FromManager, InputDriver, InputEvent, Link, MAX_TEXT, Service, TrialEvent,
    UsbEndpoint, UsbEvent, UsbRequest, VERSION,
};

// The values of a program need 6 MiB at most.
evolos_cell::main!(main, heap: 11 << 20);

/// How long the controller may take to get a USB device ready.
const ANSWER: Duration = Duration::from_secs(8);
const RETRY: Duration = Duration::from_millis(1);

#[derive(Default)]
struct Device {
    service: InputDriver,
    data: Option<Handle>,
    command: Option<Handle>,
    registers: Option<Registers<'static>>,
    /// Of its PCI device.
    ids: DeviceIds,
    dma: Option<Handle>,
    memory: Vec<Shared>,
    usb: Option<Link<UsbRequest, UsbEvent>>,
    /// Only of a driver that a person keeps, if the network uses its card.
    network: Option<CardLink>,
    is_gone: bool,
    /// Only of a driver on trial.
    workshop: Option<Link<TrialEvent, ()>>,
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
                Some((FromManager::PciDevice { vendor, device }, Some(memory)))
                    if self.registers.is_none() =>
                {
                    self.registers = Registers::map(&memory).ok();
                    self.ids = DeviceIds::pci(vendor, device);
                }
                Some((FromManager::Dma, authority)) => self.dma = authority,
                Some((FromManager::Program { provides }, Some(text))) => {
                    let text = evolos_cell::text(&text).expect("the program");
                    return (text, provides);
                }
                Some((FromManager::Connect { service, version }, Some(channel)))
                    if version == VERSION =>
                {
                    match service {
                        Service::Usb => self.usb = Some(Link::new(channel)),
                        Service::Trial => self.workshop = Some(Link::new(channel)),
                        Service::Frames => self.network = Some(CardLink::new(channel)),
                        _ => {}
                    }
                }
                Some(_) => {}
                None => {
                    let _ = wait(&[self.service.handle()], None);
                }
            }
        }
    }

    /// The network may start later or again.
    fn find_network(&mut self) {
        while let Some((message, channel)) = self.service.next_grant() {
            if let FromManager::Connect {
                service: Service::Frames,
                version: VERSION,
            } = message
            {
                self.network = channel.map(CardLink::new);
            }
        }
    }

    fn pass_frames(&mut self, card: &mut Card) {
        if let Some(network) = &mut self.network
            && network.serve_one(self.ids, card).is_err()
        {
            self.network = None;
        }
    }

    /// The program on trial has a reader, who may be slow.
    fn tell(&mut self, event: &TrialEvent) {
        if let Some(workshop) = &mut self.workshop {
            let _ = workshop.send(event);
        }
    }

    /// What the USB device looks like, if the driver has one.
    fn endpoints(&mut self) -> Result<Option<Vec<UsbEndpoint>>, String> {
        if self.usb.is_none() {
            return Ok(None);
        }
        match self.answer(ANSWER)? {
            Some(UsbEvent::Device { endpoints }) => Ok(Some(endpoints)),
            _ => {
                self.is_gone = true;
                Err("The device does not answer.".into())
            }
        }
    }

    fn rights(&self, provides: &[Service], usb: Option<Vec<UsbEndpoint>>) -> Rights {
        Rights {
            ports: self.data.is_some() && self.command.is_some(),
            registers: self.registers.as_ref().map(Registers::bytes),
            memory: self.dma.is_some(),
            input: provides.contains(&Service::Input),
            network: provides.contains(&Service::Frames),
            usb,
        }
    }

    fn flush(&mut self) {
        self.service.flush();
        if let Some(workshop) = &mut self.workshop {
            let _ = workshop.flush();
        }
    }

    /// The last lines say why the program ended, so they should arrive.
    fn finish(&mut self) {
        let end = now() + ANSWER;
        while self.workshop.as_ref().is_some_and(Link::is_behind) && now() < end {
            self.flush();
            sleep(RETRY);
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
        if self.workshop.is_none() {
            return log!("{text}");
        }
        let text = &text[..text.floor_char_boundary(MAX_TEXT)];
        self.tell(&TrialEvent::Log(text.into()));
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

    fn ask(&mut self, request: UsbRequest) {
        // If the device is gone, the wait for the answer notices it.
        if let Some(usb) = &mut self.usb {
            let _ = usb.send(&request);
        }
    }

    fn answer(&mut self, time: Duration) -> Result<Option<UsbEvent>, String> {
        let is_gone = &mut self.is_gone;
        let mut gone = |_| {
            *is_gone = true;
            String::from("The device is gone.")
        };
        let usb = self.usb.as_mut().ok_or("There is no device.")?;
        let end = now() + time;
        loop {
            usb.flush().map_err(&mut gone)?;
            if let Some((event, _)) = usb.receive().map_err(&mut gone)? {
                return Ok(Some(event));
            }
            let mut left = end.saturating_sub(now());
            if left.is_zero() {
                return Ok(None);
            }
            if usb.is_behind() {
                left = left.min(RETRY);
            }
            let _ = wait(&[usb.handle()], Some(left));
        }
    }
}

fn main() {
    let mut device = Device::default();
    let (program, provides) = device.receive();
    let device = Rc::new(RefCell::new(device));
    let result = run(&program, &provides, &device);
    let mut device = device.borrow_mut();
    match result {
        Ok(()) => device.tell(&TrialEvent::NoDevice),
        Err(_) if device.is_gone => device.tell(&TrialEvent::Gone),
        Err(error) if device.workshop.is_some() => {
            let error = &error[..error.floor_char_boundary(MAX_TEXT)];
            device.tell(&TrialEvent::Failed(error.into()));
        }
        Err(error) => {
            log!("the program failed: {error}");
            exit(1);
        }
    }
    device.finish();
}

/// Returns if there is no device.
fn run(program: &str, provides: &[Service], device: &Rc<RefCell<Device>>) -> Result<(), String> {
    let usb = device.borrow_mut().endpoints()?;
    let rights = device.borrow().rights(provides, usb);
    // The memory for the text is rounded up.
    let program = program.trim_end_matches('\0');
    let mut driver = Driver::new(program, rights, device.clone())?;
    if !driver.start()? {
        return Ok(());
    }
    device.borrow_mut().tell(&TrialEvent::Started);
    loop {
        device.borrow_mut().find_network();
        let rest = driver.round()?;
        let mut device = device.borrow_mut();
        if let Some(mut card) = driver.card() {
            device.pass_frames(&mut card);
        }
        device.flush();
        drop(device);
        sleep(rest);
    }
}
