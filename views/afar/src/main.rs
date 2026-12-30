//! Shows the screen of another computer of the unit, in the place of a view. It has no
//! rights: what comes from there is content of a stranger, and all it can reach is this
//! view, one connection and the cell `devices`.
//!
//! It only connects and ends so far, and shows nothing.
#![no_std]
#![no_main]

use evolos_cell::{Handle, api::Error, log, wait};
use evolos_protocol::{
    FromManager, FromView, Link, MANAGER, PassedEvent, PassedRequest, ROUND, RemoteEnd, Service,
    SessionEvent, SessionRequest, ToManager, ToView, VERSION,
};

type Program = Link<FromView, ToView>;
type Devices = Link<SessionEvent, SessionRequest>;
type Line = Link<PassedRequest, PassedEvent>;

// The points of a whole screen, and a tile on its way.
evolos_cell::main!(main, heap: 48 << 20);

struct Cell {
    program: Program,
    devices: Devices,
    line: Line,
}

/// Waits for all three connections. The manager gives nothing else.
fn connect() -> Cell {
    let mut manager: Link<ToManager, FromManager> = Link::new(Handle::given(MANAGER));
    let (mut program, mut devices, mut line) = (None, None, None);
    loop {
        match manager.receive().expect("the manager is gone") {
            Some((FromManager::Connect { service, version }, Some(channel)))
                if version == VERSION =>
            {
                match service {
                    Service::View => program = Some(channel),
                    Service::Session => devices = Some(channel),
                    Service::PassedLine => line = Some(channel),
                    _ => {}
                }
            }
            Some(_) => {}
            None => {
                let _ = wait(&[manager.handle()], None);
            }
        }
        if let (Some(_), Some(_), Some(_)) = (&program, &devices, &line) {
            break;
        }
    }
    Cell {
        program: Link::new(program.expect("it is there")),
        devices: Link::new(devices.expect("it is there")),
        line: Link::new(line.expect("it is there")),
    }
}

impl Cell {
    /// Returns why the session is over, as soon as it is.
    fn round(&mut self) -> Result<Option<RemoteEnd>, Error> {
        for _ in 0..ROUND {
            match self.program.receive()? {
                Some((ToView::Check(number), _)) => self.program.send(&FromView::Alive(number))?,
                Some(_) => {}
                None => break,
            }
        }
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
        let handles = [
            self.program.handle(),
            self.devices.handle(),
            self.line.handle(),
        ];
        wait(&handles, None)?;
        Ok(None)
    }
}

fn main() {
    let mut cell = connect();
    // The chat waits for it, or it takes the view for one that did not start.
    let engine = FromView::Engine("EvolOS".into());
    let end = match cell.program.send(&engine) {
        Err(_) => RemoteEnd::Fault,
        Ok(()) => loop {
            match cell.round() {
                Ok(None) => {}
                Ok(Some(end)) => break end,
                Err(error) => {
                    log!("a neighbour is gone: {error:?}");
                    break RemoteEnd::Fault;
                }
            }
        },
    };
    let _ = cell.devices.send(&SessionEvent::Ended(end));
}
