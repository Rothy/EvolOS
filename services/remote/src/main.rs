//! Sends a copy of this screen to a manager of the unit, as long as one looks. It has
//! no rights: the display gives it a copy that it can only read, and the network one
//! connection. The cell `devices` decided that it may start.
//!
//! It only connects and ends so far, and sends nothing.
#![no_std]
#![no_main]

use evolos_cell::{Handle, api::Error, log, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, PassedEvent, PassedRequest, ROUND, RemoteEnd, Service,
    SessionEvent, SessionRequest, ShowEvent, ToManager, VERSION,
};

type Devices = Link<SessionEvent, SessionRequest>;
type Line = Link<PassedRequest, PassedEvent>;
type Display = Link<(), ShowEvent>;

evolos_cell::main!(main, heap: 8 << 20);

struct Cell {
    devices: Devices,
    line: Line,
    display: Display,
}

/// Waits for all three connections. The manager gives nothing else.
fn connect() -> Cell {
    let mut manager: Link<ToManager, FromManager> = Link::new(Handle::given(MANAGER));
    let (mut devices, mut line, mut display) = (None, None, None);
    loop {
        match manager.receive().expect("the manager is gone") {
            Some((FromManager::Connect { service, version }, Some(channel)))
                if version == VERSION =>
            {
                match service {
                    Service::Session => devices = Some(channel),
                    Service::PassedLine => line = Some(channel),
                    Service::Show => display = Some(channel),
                    _ => {}
                }
            }
            Some(_) => {}
            None => {
                let _ = wait(&[manager.handle()], None);
            }
        }
        if let (Some(_), Some(_), Some(_)) = (&devices, &line, &display) {
            break;
        }
    }
    Cell {
        devices: Link::new(devices.expect("it is there")),
        line: Link::new(line.expect("it is there")),
        display: Link::new(display.expect("it is there")),
    }
}

impl Cell {
    /// Returns why the session is over, as soon as it is.
    fn round(&mut self) -> Result<Option<RemoteEnd>, Error> {
        for _ in 0..ROUND {
            match self.devices.receive()? {
                Some((SessionRequest::End(end), _)) => return Ok(Some(end)),
                Some((SessionRequest::Start(_), _)) => {}
                None => break,
            }
        }
        for _ in 0..ROUND {
            if self.line.receive()?.is_none() {
                break;
            }
        }
        for _ in 0..ROUND {
            if self.display.receive()?.is_none() {
                break;
            }
        }
        let handles = [
            self.devices.handle(),
            self.line.handle(),
            self.display.handle(),
        ];
        wait(&handles, None)?;
        Ok(None)
    }
}

fn main() {
    let mut cell = connect();
    let end = loop {
        match cell.round() {
            Ok(None) => {}
            Ok(Some(end)) => break end,
            Err(error) => {
                log!("a neighbour is gone: {error:?}");
                break RemoteEnd::Fault;
            }
        }
    };
    let _ = cell.devices.send(&SessionEvent::Ended(end));
}
