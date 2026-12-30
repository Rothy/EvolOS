//! Sends a copy of this screen to a manager of the unit, as long as one looks. It has
//! no rights: the display gives it a copy that it can only read, and the network one
//! connection. The cell `devices` decided that it may start.
//!
//! It only connects and ends so far, and sends nothing.
#![no_std]
#![no_main]

use evolos_cell::{Handle, api::Error, log, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, PassedEvent, PassedRequest, ROUND, RemoteEnd, RemoteSide, Service,
    SessionEvent, SessionRequest, ShowEvent, ToManager, VERSION,
};

type Devices = Link<SessionEvent, SessionRequest>;
type Line = Link<PassedRequest, PassedEvent>;
type Display = Link<(), ShowEvent>;

evolos_cell::main!(main, heap: 8 << 20);

struct Cell {
    devices: Devices,
    line: Line,
    /// `None` after a person at this computer stopped the session.
    display: Option<Display>,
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
                    Service::Session(RemoteSide::Shown) => devices = Some(channel),
                    Service::PassedLine(RemoteSide::Shown) => line = Some(channel),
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
        display: display.map(Link::new),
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
        // The manager ends this cell in a moment, and only it knows why.
        let Some(display) = &mut self.display else {
            wait(&[self.devices.handle()], None)?;
            return Ok(None);
        };
        for _ in 0..ROUND {
            match display.receive() {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => {
                    self.display = None;
                    return Ok(None);
                }
            }
        }
        for _ in 0..ROUND {
            match self.line.receive() {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => return Ok(Some(RemoteEnd::Line)),
            }
        }
        let handles = [self.devices.handle(), self.line.handle(), display.handle()];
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
