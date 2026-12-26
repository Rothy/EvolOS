//! A port of this PC, moved by [`evolos_recognize`].

use std::{
    io::{ErrorKind, Read, Write},
    time::{Duration, Instant},
};

use evolos_recognize::{Adapter, Answer, Event, Look, Order, SPEED, Todo, Visit, adapter};
use serialport::{SerialPort, SerialPortType};

pub struct Port {
    name: String,
    port: Box<dyn SerialPort>,
    start: Instant,
    arrived: [u8; 4096],
    count: usize,
}

/// How long to wait for something to arrive.
const STEP: Duration = Duration::from_millis(5);
/// How long the USB inside a chip may need to take a whole block.
const SENDING: Duration = Duration::from_secs(5);

impl Port {
    fn open(name: &str) -> Result<Self, String> {
        let port = serialport::new(name, SPEED).timeout(STEP).open();
        Ok(Self {
            name: name.into(),
            port: port.map_err(|error| format!("{name}: {error}"))?,
            start: Instant::now(),
            arrived: [0; 4096],
            count: 0,
        })
    }

    fn arrived(&self) -> (Duration, &[u8]) {
        (self.start.elapsed(), &self.arrived[..self.count])
    }

    fn do_all(&mut self, todo: Vec<Todo>) -> Result<(), String> {
        let done = todo.into_iter().try_for_each(|todo| self.do_one(todo));
        done.map_err(|error| format!("{}: {error}", self.name))
    }

    fn do_one(&mut self, todo: Todo) -> std::io::Result<()> {
        let port = &mut self.port;
        match todo {
            Todo::Send(data) => {
                port.set_timeout(SENDING)?;
                port.write_all(&data)?;
                port.set_timeout(STEP)?;
            }
            Todo::Speed(speed) => port.set_baud_rate(speed)?,
            Todo::Lines { dtr, rts } => {
                port.write_data_terminal_ready(dtr)?;
                port.write_request_to_send(rts)?;
                // The driver of Windows passes on DTR only with RTS.
                port.write_request_to_send(rts)?;
            }
        }
        Ok(())
    }

    fn wait(&mut self) -> Result<(), String> {
        self.count = match self.port.read(&mut self.arrived) {
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::TimedOut => 0,
            Err(error) => return Err(format!("{}: {error}", self.name)),
        };
        Ok(())
    }
}

pub fn look_at(name: &str, mut look: Look) -> Result<Answer, String> {
    let mut port = Port::open(name)?;
    loop {
        let (now, arrived) = port.arrived();
        let progress = look.next(now, arrived);
        port.do_all(progress.todo)?;
        if let Some(answer) = progress.answer {
            return Ok(answer);
        }
        port.wait()?;
    }
}

/// A chip that waits for orders.
pub struct Stay {
    port: Port,
    visit: Visit,
}

impl Stay {
    /// Also returns what the chip says about itself.
    pub fn begin(name: &str) -> Result<(Self, Event), String> {
        let mut stay = Self {
            port: Port::open(name)?,
            visit: Visit::new(adapter_of(name)?),
        };
        let event = stay.event()?;
        Ok((stay, event))
    }

    pub fn order(&mut self, order: Order) -> Result<Event, String> {
        self.visit.order(order);
        self.port.count = 0;
        self.event()
    }

    fn event(&mut self) -> Result<Event, String> {
        loop {
            let (now, arrived) = self.port.arrived();
            let step = self.visit.next(now, arrived);
            self.port.do_all(step.todo)?;
            if let Some(event) = step.event {
                return Ok(event);
            }
            self.port.wait()?;
        }
    }
}

fn adapter_of(name: &str) -> Result<Option<Adapter>, String> {
    let ports = serialport::available_ports().map_err(|error| error.to_string())?;
    let found = ports
        .into_iter()
        .find(|port| port.port_name.eq_ignore_ascii_case(name));
    match found.map(|port| port.port_type) {
        Some(SerialPortType::UsbPort(usb)) => Ok(adapter(
            usb.vid,
            usb.pid,
            usb.product.as_deref().unwrap_or(""),
        )),
        Some(_) => Err(format!("{name} is not connected over USB.")),
        None => Err(format!("{name}: there is no such port.")),
    }
}
