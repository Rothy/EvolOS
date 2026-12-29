//! What a program can do as the driver of a USB camera that does not follow the
//! standard. It switches the camera on and off and describes its packets. The
//! packets themselves never reach the program.

mod said;

use alloc::{boxed::Box, format, rc::Rc, string::String, vec::Vec};
use core::{cell::RefCell, time::Duration};
use evolos_camera::{
    camera::{Bus, Camera},
    described::Described,
    descriptor::{Way, ways},
    model::{Device, Model, Piece, Source},
    picture::Picture,
};
use evolos_protocol::{
    CameraEvent, CameraMode, CameraRequest, MAX_TRANSFER, UsbProblem, UsbRequest,
};
use evolos_script::{Expression, Machine, Value};
use said::Said;

use crate::{
    Driver, START, call,
    calls::{Given, State},
    usb::{Answer, transfer},
};

/// The driver of the controller has its own limits, which are shorter.
const ANSWER: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Sight {
    pub modes: Vec<CameraMode>,
    /// After `start`.
    pub is_settled: bool,
    /// Why the program has to end. Its calls for the camera cannot say it.
    problem: Option<String>,
    /// What came of the last stream.
    report: String,
}

pub fn camera(state: &mut State, function: &str, given: &Given) -> Result<Value, String> {
    if function != "modes" {
        return given.unknown("camera.modes");
    }
    if state.sight.is_settled {
        return Err("camera.modes belongs into start.".into());
    }
    state.sight.modes = said::modes(given.value(0))?;
    Ok(Value::Undefined)
}

/// The camera on loan.
#[derive(Clone)]
pub struct Loan(Rc<RefCell<State>>);

impl Loan {
    fn send(&self, request: UsbRequest) -> Answer {
        let state = &mut *self.0.borrow_mut();
        match transfer(state, request, ANSWER) {
            Ok(answer) => answer.unwrap_or(Err(UsbProblem::Failed)),
            Err(problem) => {
                state.sight.problem.get_or_insert(problem);
                Err(UsbProblem::Failed)
            }
        }
    }
}

impl Device for Loan {
    fn ask(
        &mut self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        length: u16,
    ) -> Result<Vec<u8>, UsbProblem> {
        self.send(UsbRequest::Control {
            kind,
            request,
            value,
            index,
            data: Vec::new(),
            length,
        })
    }

    fn tell(
        &mut self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
    ) -> Result<(), UsbProblem> {
        let answer = self.send(UsbRequest::Control {
            kind,
            request,
            value,
            index,
            data: data.into(),
            length: 0,
        });
        answer.map(|_| ())
    }
}

impl Bus for Loan {
    fn stream(&mut self, source: &Source) -> Result<(), UsbProblem> {
        self.send(UsbRequest::Stream {
            interface: source.interface,
            setting: source.setting,
            endpoint: source.endpoint,
        })?;
        self.0.borrow_mut().usb.begin_stream(source.endpoint);
        Ok(())
    }

    fn quiet(&mut self, source: &Source) {
        self.0.borrow_mut().usb.end_stream();
        // It may have ended meanwhile.
        let _ = self.send(UsbRequest::Quiet {
            endpoint: source.endpoint,
        });
        self.0.borrow_mut().usb.end_stream();
    }
}

/// The program as the part of the camera driver that knows this camera.
struct Programmed {
    machine: Rc<RefCell<Machine>>,
    state: Rc<RefCell<State>>,
    begin: Expression,
    go: Option<Expression>,
    end: Option<Expression>,
    ways: Vec<Way>,
    described: Option<Described>,
}

impl Programmed {
    fn begin(&mut self, device: &mut dyn Device, mode: usize) -> Result<Option<Source>, String> {
        if self.ways.is_empty() {
            self.ways = read_ways(device);
            let list = said::list(&self.ways);
            self.state.borrow_mut().write(&list);
        }
        let number = Value::Number(mode as f64);
        let machine = &mut *self.machine.borrow_mut();
        let value = call(machine, &self.state, &self.begin, &[number], START)?;
        if value.as_flag() == Some(false) {
            return Ok(None);
        }
        let said = Said::read(&value)?;
        let way = said.choose(&self.ways)?;
        let mode = self.state.borrow().sight.modes[mode];
        let described = Described::new(said.layout, mode, way.is_isochronous);
        self.described = Some(described.ok_or(
            "What begin returns has to say how a picture ends, with first, last or turn.",
        )?);
        Ok(Some(Source {
            interface: way.interface,
            setting: way.setting,
            endpoint: way.endpoint,
            payload: (!way.is_isochronous).then_some(said.payload),
        }))
    }

    fn run(&self, function: &Expression, values: &[Value]) {
        let machine = &mut *self.machine.borrow_mut();
        if let Err(problem) = call(machine, &self.state, function, values, START) {
            self.give_up(problem);
        }
    }

    fn give_up(&self, problem: String) {
        let sight = &mut self.state.borrow_mut().sight;
        sight.problem.get_or_insert(problem);
    }
}

fn read_ways(device: &mut dyn Device) -> Vec<Way> {
    const CONFIGURATION: u16 = 2 << 8;
    const HEAD: u16 = 9;
    let mut read = |length| device.ask(0x80, 6, CONFIGURATION, 0, length);
    let head = read(HEAD).unwrap_or_default();
    let Some(&[low, high]) = head.get(2..4) else {
        return Vec::new();
    };
    let length = u16::from_le_bytes([low, high]).clamp(HEAD, MAX_TRANSFER as u16);
    ways(&read(length).unwrap_or_default())
}

impl Model for Programmed {
    fn modes(&self) -> Vec<CameraMode> {
        self.state.borrow().sight.modes.clone()
    }

    fn start(&mut self, device: &mut dyn Device, mode: usize) -> Result<Source, UsbProblem> {
        self.described = None;
        let source = self.begin(device, mode).unwrap_or_else(|problem| {
            self.give_up(problem);
            None
        });
        source.ok_or(UsbProblem::Refused)
    }

    fn started(&mut self, _: &mut dyn Device, mode: usize) {
        if let Some(go) = &self.go {
            self.run(go, &[Value::Number(mode as f64)]);
        }
    }

    fn read(&mut self, piece: Piece, picture: &mut Picture) {
        if let Some(described) = &mut self.described {
            described.read(piece, picture);
        }
    }

    fn stop(&mut self, _: &mut dyn Device) {
        if let Some(described) = self.described.take() {
            let state = &mut *self.state.borrow_mut();
            state.sight.report = described.report();
            let report = state.sight.report.clone();
            state.write(&report);
        }
        if let Some(end) = &self.end {
            self.run(end, &[]);
        }
    }
}

impl Driver {
    pub fn has_camera(&self) -> bool {
        !self.state.borrow().sight.modes.is_empty()
    }

    /// The camera and the connection to it, off at first. Only the first time
    /// needs room for its pictures.
    pub fn camera<E>(
        &mut self,
        room: impl FnOnce() -> Result<Picture, E>,
    ) -> Result<(&mut Camera, Loan), E> {
        let camera = match self.camera.take() {
            Some(camera) => camera,
            None => {
                let read = |text, names: &[&str]| Expression::read(text, names).expect("a call");
                let model = Programmed {
                    machine: self.machine.clone(),
                    state: self.state.clone(),
                    begin: read("begin(mode)", &["mode"]),
                    go: self.has_go.then(|| read("go(mode)", &["mode"])),
                    end: self.has_end.then(|| read("end()", &[])),
                    ways: Vec::new(),
                    described: None,
                };
                Camera::new(Box::new(model), room()?)
            }
        };
        Ok((self.camera.insert(camera), Loan(self.state.clone())))
    }

    /// Takes what the camera sent. The error ends the program.
    pub fn arrived(&mut self) -> Result<Option<CameraEvent>, String> {
        let outside = self.state.borrow().outside();
        for _ in 0..evolos_protocol::ROUND {
            let Some(event) = outside.borrow_mut().answer(Duration::ZERO)? else {
                break;
            };
            self.state.borrow_mut().usb.arrive(event);
        }
        let now = outside.borrow().now();
        while let Some((endpoint, part, lengths)) = self.next_packets() {
            let mut outside = outside.borrow_mut();
            if let Some(camera) = &mut self.camera {
                outside.packets(part, &lengths, &mut |packet| camera.packet(packet, now));
            }
            outside.ask(UsbRequest::Free { endpoint, part });
        }
        let has_broken = self.state.borrow_mut().usb.has_broken();
        let event = match &mut self.camera {
            Some(camera) if has_broken => camera.broke(&mut Loan(self.state.clone())),
            _ => None,
        };
        self.problem()?;
        Ok(event)
    }

    fn next_packets(&self) -> Option<(u8, u8, Vec<u16>)> {
        self.state.borrow_mut().usb.next_packets()
    }

    /// What went wrong in the program while the camera was used.
    pub fn problem(&self) -> Result<(), String> {
        let problem = self.state.borrow_mut().sight.problem.take();
        problem.map_or(Ok(()), Err)
    }

    pub fn switch_off(&mut self) -> Result<(), String> {
        let now = self.state.borrow().now();
        if let Some(camera) = &mut self.camera {
            camera.request(CameraRequest::Stop, now, &mut Loan(self.state.clone()));
        }
        self.problem()
    }

    /// Switches the camera on until the first whole picture is there. This shows
    /// whether the program describes its camera well, before a person looks.
    pub fn look<E>(&mut self, room: impl FnOnce() -> Result<Picture, E>) -> Result<(), String> {
        let state = self.state.clone();
        let outside = state.borrow().outside();
        let now = || outside.borrow().now();
        let began = now();
        let (camera, mut loan) = self
            .camera(room)
            .map_err(|_| "There is no memory left for the pictures.")?;
        let mode = camera.modes()[0];
        let mut event = camera.request(CameraRequest::Start { mode: 0 }, began, &mut loan);
        loop {
            self.problem()?;
            match event {
                Some(CameraEvent::Picture { length, .. }) => {
                    let CameraMode { width, height, .. } = mode;
                    let time = now().saturating_sub(began).as_millis();
                    state.borrow_mut().write(&format!(
                        "The first whole picture with {width} x {height} points and {length} \
                         bytes came after {time} ms."
                    ));
                    return self.switch_off();
                }
                Some(_) => {
                    let report = &state.borrow().sight.report;
                    let reason = match report.is_empty() {
                        true => "it does not take the first mode",
                        false => "no whole picture came",
                    };
                    return Err(format!("The camera shows nothing: {reason}. {report}"));
                }
                None => {}
            }
            let camera = self.camera.as_mut().expect("it is on");
            let time = camera.rest(now()).unwrap_or_default();
            if let Some(answer) = outside.borrow_mut().answer(time)? {
                state.borrow_mut().usb.arrive(answer);
            }
            event = self.arrived()?;
            if event.is_none() {
                let camera = self.camera.as_mut().expect("it is on");
                event = camera.next(now(), &mut loan, |_| {});
            }
        }
    }
}
