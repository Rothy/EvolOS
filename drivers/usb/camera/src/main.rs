//! One camera in a cell of its own. The manager starts it when a person opens
//! the camera, and ends it when nobody looks any more.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{vec, vec::Vec};
use core::{ops::Range, time::Duration};
use evolos_camera::{
    camera::{Bus, Camera},
    model::{About, Device, Source, model_for},
};
use evolos_cell::{
    Handle, Registers,
    api::{Error, Rights},
    log, now, wait,
};
use evolos_protocol::{
    CameraEvent, CameraRequest, FromManager, Link, MANAGER, MAX_PICTURE, MAX_TRANSFER, ROUND,
    STREAM_MEMORY, STREAM_PARTS, Service, ToManager, UsbEvent, UsbProblem, UsbRequest, VERSION,
    packets,
};

// Two pictures and a little more.
evolos_cell::main!(main, heap: 2 * MAX_PICTURE as u64 + (1 << 20));

/// The driver of the controller has its own limits, which are shorter.
const ANSWER: Duration = Duration::from_secs(10);
/// While the other side does not read.
const RETRY: Duration = Duration::from_millis(1);

type Viewer = Link<CameraEvent, CameraRequest>;

/// The camera on loan.
struct Port {
    link: Link<UsbRequest, UsbEvent>,
    memory: Option<Registers<'static>>,
}

/// Copies whole words, because both sides see this memory.
fn read(memory: &Registers, place: Range<usize>, target: &mut Vec<u8>) {
    target.clear();
    let words = place.clone().step_by(8);
    target.extend(words.flat_map(|offset| memory.read::<u64>(offset).to_le_bytes()));
    target.truncate(place.len());
}

fn write(memory: &Registers, bytes: &[u8]) {
    for (index, word) in bytes.chunks(8).enumerate() {
        let mut all = [0; 8];
        all[..word.len()].copy_from_slice(word);
        memory.write(index * 8, u64::from_le_bytes(all));
    }
}

impl Port {
    fn send(&mut self, request: &UsbRequest) {
        self.link.send(request).expect("the camera is gone");
    }

    /// Packets of a stream that is about to end no longer count.
    fn answer(&mut self, endpoint: u8) -> Result<Vec<u8>, UsbProblem> {
        let end = now() + ANSWER;
        let mut all = Vec::new();
        loop {
            self.link.flush().expect("the camera is gone");
            match self.link.receive().expect("the camera is gone") {
                Some((
                    UsbEvent::Part {
                        endpoint: at,
                        bytes,
                    },
                    _,
                )) if at == endpoint => {
                    all.extend(bytes);
                }
                Some((
                    UsbEvent::Done {
                        endpoint: at,
                        bytes,
                    },
                    _,
                )) if at == endpoint => {
                    all.extend(bytes);
                    return Ok(all);
                }
                Some((
                    UsbEvent::Failed {
                        endpoint: at,
                        problem,
                    },
                    _,
                )) if at == endpoint => {
                    return Err(problem);
                }
                Some((UsbEvent::Stream { endpoint: at }, memory)) if at == endpoint => {
                    if let Some(memory) = memory {
                        let memory = Registers::map_to_read(&memory).expect("room for the stream");
                        assert_eq!(memory.bytes(), STREAM_MEMORY);
                        self.memory = Some(memory);
                    }
                    return Ok(all);
                }
                Some(_) => {}
                None => {
                    let left = end.saturating_sub(now());
                    wait(&[self.link.handle()], Some(left)).expect("the camera does not answer");
                }
            }
        }
    }

    fn control(
        &mut self,
        (kind, request, value, index): (u8, u8, u16, u16),
        data: Vec<u8>,
        length: u16,
    ) -> Result<Vec<u8>, UsbProblem> {
        self.send(&UsbRequest::Control {
            kind,
            request,
            value,
            index,
            data,
            length,
        });
        self.answer(0)
    }

    /// Reads one of the descriptors that every device has.
    fn descriptor(&mut self, kind: u16, length: usize) -> Vec<u8> {
        let what = (0x80, 6, kind << 8, 0);
        let answer = self.control(what, vec![], length as u16);
        answer.expect("the camera does not describe itself")
    }
}

impl Device for Port {
    fn ask(
        &mut self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        length: u16,
    ) -> Result<Vec<u8>, UsbProblem> {
        self.control((kind, request, value, index), vec![], length)
    }

    fn tell(
        &mut self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
    ) -> Result<(), UsbProblem> {
        let answer = self.control((kind, request, value, index), data.into(), 0);
        answer.map(|_| ())
    }
}

impl Bus for Port {
    fn stream(&mut self, source: &Source) -> Result<(), UsbProblem> {
        self.send(&UsbRequest::Stream {
            interface: source.interface,
            setting: source.setting,
            endpoint: source.endpoint,
        });
        self.answer(source.endpoint).map(|_| ())
    }

    fn quiet(&mut self, source: &Source) {
        let endpoint = source.endpoint;
        self.send(&UsbRequest::Quiet { endpoint });
        // It may have ended meanwhile.
        let _ = self.answer(endpoint);
    }
}

/// Waits for both connections. The manager gives nothing else.
fn connect() -> (Port, Viewer) {
    let mut manager: Link<ToManager, FromManager> = Link::new(Handle::given(MANAGER));
    let (mut port, mut viewer) = (None, None);
    loop {
        match manager.receive().expect("the manager is gone") {
            Some((FromManager::Connect { service, version }, Some(channel)))
                if version == VERSION =>
            {
                match service {
                    Service::Usb => port = Some(channel),
                    Service::Camera => viewer = Some(channel),
                    _ => {}
                }
            }
            Some(_) => {}
            None => {
                let _ = wait(&[manager.handle()], None);
            }
        }
        if let (Some(_), Some(_)) = (&port, &viewer) {
            break;
        }
    }
    let port = Port {
        link: Link::new(port.expect("it is there")),
        memory: None,
    };
    (port, Link::new(viewer.expect("it is there")))
}

fn camera(port: &mut Port) -> Option<Camera> {
    const DEVICE: u16 = 1;
    const CONFIGURATION: u16 = 2;
    let device = port.descriptor(DEVICE, 18);
    let word = |data: &[u8], place: usize| {
        let bytes = data.get(place..).and_then(|rest| rest.first_chunk());
        bytes.map_or(0, |bytes| u16::from_le_bytes(*bytes))
    };
    let head = port.descriptor(CONFIGURATION, 9);
    let length = usize::from(word(&head, 2));
    if length > MAX_TRANSFER {
        log!("the camera has {length} bytes to say, only {MAX_TRANSFER} are read");
    }
    let configuration = port.descriptor(CONFIGURATION, length.clamp(9, MAX_TRANSFER));
    model_for(&About {
        vendor: word(&device, 8),
        product: word(&device, 10),
        configuration: &configuration,
    })
    .map(Camera::new)
}

struct Cell {
    port: Port,
    viewer: Viewer,
    camera: Camera,
    memory: Registers<'static>,
    packet: Vec<u8>,
}

impl Cell {
    fn arrived(&mut self) -> Result<(), Error> {
        for _ in 0..ROUND {
            match self.port.link.receive()? {
                Some((
                    UsbEvent::Packets {
                        endpoint,
                        part,
                        lengths,
                    },
                    _,
                )) => {
                    let start = usize::from(part) * (STREAM_MEMORY / STREAM_PARTS);
                    let now = now();
                    for place in packets(&lengths) {
                        let known = self.port.memory.as_ref().zip(place);
                        let fits = known.filter(|(_, it)| start + it.end <= STREAM_MEMORY);
                        let packet = fits.map(|(memory, it)| {
                            read(memory, start + it.start..start + it.end, &mut self.packet);
                            &self.packet[..]
                        });
                        self.camera.packet(packet, now);
                    }
                    self.port.link.send(&UsbRequest::Free { endpoint, part })?;
                }
                Some((UsbEvent::Failed { .. }, _)) => {
                    if let Some(event) = self.camera.broke(&mut self.port) {
                        self.viewer.send(&event)?;
                    }
                }
                Some(_) => {}
                None => break,
            }
        }
        Ok(())
    }

    fn round(&mut self) -> Result<(), Error> {
        self.arrived()?;
        for _ in 0..ROUND {
            let Some((request, _)) = self.viewer.receive()? else {
                break;
            };
            if let Some(event) = self.camera.request(request, now(), &mut self.port) {
                self.viewer.send(&event)?;
            }
        }
        let memory = self.memory;
        let show = |bytes: &[u8]| write(&memory, bytes);
        if let Some(event) = self.camera.next(now(), &mut self.port, show) {
            self.viewer.send(&event)?;
        }
        self.viewer.flush()?;
        self.port.link.flush()?;
        let is_behind = self.viewer.is_behind() || self.port.link.is_behind();
        let rest = self.camera.rest(now());
        let limit = if is_behind { Some(RETRY) } else { rest };
        match wait(&[self.viewer.handle(), self.port.link.handle()], limit) {
            Ok(_) | Err(Error::TimedOut) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

fn main() {
    let (mut port, mut viewer) = connect();
    let Some(camera) = camera(&mut port) else {
        log!("this camera has no pictures that EvolOS understands");
        let _ = viewer.send(&CameraEvent::Camera { modes: vec![] });
        let _ = wait(&[viewer.handle()], None);
        return;
    };
    log!("a camera with {} modes", camera.modes().len());
    let handle = Handle::memory(MAX_PICTURE as u64).expect("room for a picture");
    let memory = Registers::map(&handle).expect("room for a picture");
    let modes = camera.modes().into();
    let result = viewer.give(&CameraEvent::Camera { modes }, handle, Rights::READ);
    result.expect("somebody looks");
    let mut cell = Cell {
        port,
        viewer,
        camera,
        memory,
        packet: Vec::new(),
    };
    while cell.round().is_ok() {}
}
