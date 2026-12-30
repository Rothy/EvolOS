//! Shows the screen of another computer of the unit, in the place of a view. It has no
//! rights: what comes from there is content of a stranger, and all it can reach is this
//! view, one connection and the cell `devices`.
//!
//! It only connects and ends so far, and shows nothing.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec;
use evolos_cell::{Handle, api::Error, log, wait};
use evolos_protocol::{
    FromManager, FromView, Link, MANAGER, PassedEvent, PassedRequest, ROUND, RemoteEnd, RemoteSide,
    Service, SessionEvent, SessionRequest, ToManager, ToView, VERSION,
};

type Program = Link<FromView, ToView>;
type Devices = Link<SessionEvent, SessionRequest>;
type Line = Link<PassedRequest, PassedEvent>;

// The points of a whole screen, and a tile on its way.
evolos_cell::main!(main, heap: 48 << 20);

struct Cell {
    program: Program,
    /// Both are `None` after the end.
    devices: Option<Devices>,
    line: Option<Line>,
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
                    Service::Session(RemoteSide::Looker) => devices = Some(channel),
                    Service::PassedLine(RemoteSide::Looker) => line = Some(channel),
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
        devices: devices.map(Link::new),
        line: line.map(Link::new),
    }
}

impl Cell {
    /// Fails as soon as the chat has closed the view.
    fn round(&mut self) -> Result<(), Error> {
        for _ in 0..ROUND {
            match self.program.receive()? {
                Some((ToView::Check(number), _)) => self.program.send(&FromView::Alive(number))?,
                Some(_) => {}
                None => break,
            }
        }
        if let Some(end) = self.end() {
            self.over(end);
        }
        let mut handles = vec![self.program.handle()];
        handles.extend(self.devices.as_ref().map(Link::handle));
        handles.extend(self.line.as_ref().map(Link::handle));
        wait(&handles, None)?;
        Ok(())
    }

    /// Why the session is over, as soon as it is.
    fn end(&mut self) -> Option<RemoteEnd> {
        for _ in 0..ROUND {
            match self.devices.as_mut()?.receive() {
                Ok(Some((SessionRequest::End(end), _))) => return Some(end),
                Ok(Some((SessionRequest::Start(_), _))) => {}
                Ok(None) => break,
                Err(_) => return Some(RemoteEnd::Fault),
            }
        }
        for _ in 0..ROUND {
            match self.line.as_mut()?.receive() {
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => return Some(RemoteEnd::Line),
            }
        }
        None
    }

    /// The last picture stays until the chat closes the view.
    fn over(&mut self, end: RemoteEnd) {
        log!("over: {end:?}");
        self.line = None;
        if let Some(mut devices) = self.devices.take() {
            let _ = devices.send(&SessionEvent::Ended(end));
        }
    }
}

fn main() {
    let mut cell = connect();
    // The chat waits for it, or it takes the view for one that did not start.
    let engine = FromView::Engine("EvolOS".into());
    if cell.program.send(&engine).is_ok() {
        while cell.round().is_ok() {}
    }
}
