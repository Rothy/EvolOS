//! One cell for each driver that is a program. It gets the program and the
//! rights to its device from the manager.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{rc::Rc, string::String, vec::Vec};
use core::{cell::RefCell, time::Duration};
use evolos_camera::viewer::{Stream, Viewer, room};
use evolos_cell::{DeviceMemory, Handle, Memory, Registers, Shared, exit, log, now, sleep, wait};
use evolos_driver::{Area, Card, Driver, Outside, Port, Rights};
use evolos_protocol::{
    CardLink, DeviceIds, FromManager, InputDriver, InputEvent, Link, MAX_TEXT, PciRange, Service,
    TrialEvent, UsbEndpoint, UsbEvent, UsbRequest, VERSION,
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
    registers: Option<Lent>,
    /// Of its PCI device.
    ids: DeviceIds,
    dma: Option<Handle>,
    memory: Vec<Shared>,
    usb: Option<Link<UsbRequest, UsbEvent>>,
    /// Of its USB device, once a camera was on.
    stream: Option<Stream>,
    /// A program that wants to show the pictures of the camera.
    viewer: Option<Handle>,
    /// Only of a driver that a person keeps, if the network uses its card.
    network: Option<CardLink>,
    is_gone: bool,
    /// Only of a driver on trial.
    workshop: Option<Link<TrialEvent, ()>>,
}

/// The registers of the PCI device.
struct Lent {
    place: Place,
    /// Where they begin in this memory. The program gets nothing around them.
    start: usize,
    bytes: usize,
}

enum Place {
    Memory(Registers<'static>),
    Ports(Handle),
}

impl Lent {
    fn new(handle: Handle, range: PciRange, start: usize) -> Option<Self> {
        let bytes = range.bytes as usize;
        let place = if range.are_ports {
            Place::Ports(handle)
        } else {
            let registers = Registers::map(&handle).ok()?;
            let end = start.checked_add(bytes)?;
            (end <= registers.bytes()).then_some(Place::Memory(registers))?
        };
        Some(Lent {
            place,
            start,
            bytes,
        })
    }

    fn read(&self, offset: usize, bytes: u8) -> u32 {
        match &self.place {
            Place::Memory(registers) => read(registers, self.start + offset, bytes),
            Place::Ports(ports) => ports.port_read(offset as u16, bytes).unwrap_or(u32::MAX),
        }
    }

    fn write(&self, offset: usize, bytes: u8, value: u32) {
        match &self.place {
            Place::Memory(registers) => write(registers, self.start + offset, bytes, value),
            Place::Ports(ports) => {
                let _ = ports.port_write(offset as u16, bytes, value);
            }
        }
    }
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
                Some((
                    FromManager::LentDevice {
                        vendor,
                        device,
                        range,
                        start,
                    },
                    Some(handle),
                )) if self.registers.is_none() => {
                    self.registers = Lent::new(handle, range, start.into());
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
                        service => self.connect(service, channel),
                    }
                }
                Some(_) => {}
                None => {
                    let _ = wait(&[self.service.handle()], None);
                }
            }
        }
    }

    fn connect(&mut self, service: Service, channel: Handle) {
        match service {
            Service::Frames => self.network = Some(CardLink::new(channel)),
            Service::Camera => self.viewer = Some(channel),
            _ => {}
        }
    }

    /// The network may start later or again, and people open and close a camera.
    fn find_users(&mut self) {
        while let Some((message, channel)) = self.service.next_grant() {
            if let (
                FromManager::Connect {
                    service,
                    version: VERSION,
                },
                Some(channel),
            ) = (message, channel)
            {
                self.connect(service, channel);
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
            registers: self.registers.as_ref().map(|lent| lent.bytes),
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

    /// Waits until something has to be done for the camera.
    fn rest(&self, viewer: Option<&Viewer>, rest: Option<Duration>, due: Duration) {
        let usb = self.usb.as_ref();
        let is_behind = viewer.is_some_and(Viewer::is_behind) || usb.is_some_and(Link::is_behind);
        let round = (due != Duration::MAX).then(|| due.saturating_sub(now()));
        let retry = is_behind.then_some(RETRY);
        let limit = [rest, round, retry].into_iter().flatten().min();
        let mut all = Vec::from([self.service.handle()]);
        all.extend(usb.map(Link::handle));
        all.extend(viewer.map(Viewer::handle));
        let _ = wait(&all, limit);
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
            (Area::Registers, Some(registers)) => registers.read(offset, bytes),
            (Area::Registers, None) => u32::MAX,
        }
    }

    fn write(&mut self, area: Area, offset: usize, bytes: u8, value: u32) {
        match (area, &self.registers) {
            (Area::Memory(block), _) => write(&self.memory[block], offset, bytes, value),
            (Area::Registers, Some(registers)) => registers.write(offset, bytes, value),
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
            if let Some((event, memory)) = usb.receive().map_err(&mut gone)? {
                if let Some(memory) = memory {
                    self.stream = Some(Stream::new(&memory));
                }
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

    fn packets(&mut self, part: u8, lengths: &[u16], each: &mut dyn FnMut(Option<&[u8]>)) {
        if let Some(stream) = &mut self.stream {
            stream.read(part, lengths, each);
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
    if driver.has_camera() && device.borrow().workshop.is_some() {
        driver.look(room)?;
    }
    device.borrow_mut().tell(&TrialEvent::Started);
    if driver.has_camera() {
        return serve_camera(driver, device);
    }
    loop {
        device.borrow_mut().find_users();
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

/// The camera is on only while somebody looks.
fn serve_camera(mut driver: Driver, device: &Rc<RefCell<Device>>) -> Result<(), String> {
    let mut viewer: Option<Viewer> = None;
    let mut due = now();
    loop {
        device.borrow_mut().find_users();
        if now() >= due {
            due = driver.round()?.saturating_add(now());
        }
        let channel = device.borrow_mut().viewer.take();
        if let Some(channel) = channel {
            driver.switch_off()?;
            let camera = driver.camera(room);
            let (camera, _) = camera.map_err(|_| "There is no memory left for the pictures.")?;
            viewer = Viewer::new(channel, camera).ok();
        }
        let event = driver.arrived()?;
        let mut rest = None;
        if let Some(open) = &mut viewer {
            let (camera, mut bus) = driver.camera(room).expect("it has its room");
            let served = open.tell(event);
            if served
                .and_then(|()| open.serve(camera, &mut bus, now))
                .is_ok()
            {
                rest = camera.rest(now());
            } else {
                viewer = None;
                driver.switch_off()?;
            }
            driver.problem()?;
        }
        let mut device = device.borrow_mut();
        device.flush();
        device.rest(viewer.as_ref(), rest, due);
    }
}
