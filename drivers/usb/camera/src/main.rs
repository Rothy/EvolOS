//! One camera in a cell of its own. The manager starts it when a person opens
//! the camera, and ends it when nobody looks any more.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{vec, vec::Vec};
use core::time::Duration;
use evolos_camera::{
    camera::{Bus, Camera},
    model::{About, Device, Source, model_for},
    viewer::{Stream, Viewer, room},
};
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    CameraEvent, CameraRequest, FromManager, Link, MANAGER, MAX_TRANSFER, ROUND, Service,
    ToManager, UsbEvent, UsbProblem, UsbRequest, VERSION,
};

// The pictures lie outside.
evolos_cell::main!(main, heap: 1 << 20);

/// The driver of the controller has its own limits, which are shorter.
const ANSWER: Duration = Duration::from_secs(10);
/// While the other side does not read.
const RETRY: Duration = Duration::from_millis(1);

/// The camera on loan.
struct Port {
    link: Link<UsbRequest, UsbEvent>,
    stream: Option<Stream>,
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
                        self.stream = Some(Stream::new(&memory));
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
fn connect() -> (Port, Handle) {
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
        stream: None,
    };
    (port, viewer.expect("it is there"))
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
    let model = model_for(&About {
        vendor: word(&device, 8),
        product: word(&device, 10),
        configuration: &configuration,
    })?;
    Some(Camera::new(model, room().expect("room for the pictures")))
}

struct Cell {
    port: Port,
    viewer: Viewer,
    camera: Camera,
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
                    let now = now();
                    if let Some(stream) = &mut self.port.stream {
                        stream.read(part, &lengths, |packet| self.camera.packet(packet, now));
                    }
                    self.port.link.send(&UsbRequest::Free { endpoint, part })?;
                }
                Some((UsbEvent::Failed { .. }, _)) => {
                    self.viewer.tell(self.camera.broke(&mut self.port))?;
                }
                Some(_) => {}
                None => break,
            }
        }
        Ok(())
    }

    fn round(&mut self) -> Result<(), Error> {
        self.arrived()?;
        self.viewer.serve(&mut self.camera, &mut self.port, now)?;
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
    let (mut port, viewer) = connect();
    let Some(camera) = camera(&mut port) else {
        log!("this camera has no pictures that EvolOS understands");
        let mut viewer: Link<CameraEvent, CameraRequest> = Link::new(viewer);
        let _ = viewer.send(&CameraEvent::Camera { modes: vec![] });
        let _ = wait(&[viewer.handle()], None);
        return;
    };
    log!("a camera with {} modes", camera.modes().len());
    let viewer = Viewer::new(viewer, &camera).expect("somebody looks");
    let mut cell = Cell {
        port,
        viewer,
        camera,
    };
    while cell.round().is_ok() {}
}
