//! Shows the screen of another computer of the unit, in the place of a view. It has no
//! rights: what comes from there is content of a stranger, and all it can reach is this
//! view, one connection and the cell `devices`.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec;
use core::{slice, time::Duration};
use evolos_afar::Looking;
use evolos_cell::{Handle, api::Error, log, now, sleep, wait};
use evolos_protocol::{
    FromManager, FromView, Link, MANAGER, MAX_TEXT, PassedEvent, PassedRequest, ROUND, RemoteEnd,
    RemoteSide, Service, SessionEvent, SessionRequest, ToManager, ToView, VERSION,
};
use evolos_random::{fill, use_seed};

type Program = Link<FromView, ToView>;
type Devices = Link<SessionEvent, SessionRequest>;
type Line = Link<PassedRequest, PassedEvent>;

// The points of the largest screen, twice: the last whole picture, and the next one. Each
// of them needs 27 MiB.
evolos_cell::main!(main, heap: 58 << 20);

/// While the other side does not read.
const RETRY: Duration = Duration::from_millis(1);

struct Cell {
    looking: Looking,
    program: Program,
    window: &'static mut [u32],
    /// Both are `None` after the end.
    devices: Option<Devices>,
    line: Option<Line>,
    /// The program has got the first one.
    has_picture: bool,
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
        looking: Looking::new(fill),
        program: Link::new(program.expect("it is there")),
        window: &mut [],
        devices: devices.map(Link::new),
        line: line.map(Link::new),
        has_picture: false,
    }
}

fn map(memory: &Handle) -> Result<&'static mut [u32], Error> {
    let points = memory.size()? as usize / size_of::<u32>();
    let start = memory.map(true)?;
    // SAFETY: Mapped until the cell ends, and all bytes are valid numbers. The
    // program only looks at them after `Drawn`, and nothing changes until `Shown`.
    Ok(unsafe { slice::from_raw_parts_mut(start.cast(), points) })
}

impl Cell {
    /// Fails as soon as the chat has closed the view.
    fn round(&mut self) -> Result<(), Error> {
        for _ in 0..ROUND {
            let Some((event, memory)) = self.program.receive()? else {
                break;
            };
            if let (ToView::Size { .. }, Some(memory)) = (&event, memory) {
                self.window = map(&memory)?;
            }
            self.looking.take(event, now());
        }
        self.look_at_devices();
        self.look_at_line();
        self.looking.draw(self.window, now());
        self.send();
        self.program.flush()?;
        while !self.program.is_behind()
            && let Some(message) = self.looking.viewer.next_message()
        {
            if !self.has_picture && matches!(message, FromView::Drawn { .. }) {
                self.has_picture = true;
                log!("the first picture is here");
            }
            self.program.send(&message)?;
        }
        self.rest()
    }

    fn look_at_devices(&mut self) {
        for _ in 0..ROUND {
            let Some(devices) = &mut self.devices else {
                break;
            };
            match devices.receive() {
                Ok(Some((request, _))) => {
                    if let SessionRequest::Start(start) = &request {
                        use_seed(Some(start.seed.clone()));
                    }
                    self.looking.request(request, now());
                }
                Ok(None) => break,
                Err(_) => {
                    self.devices = None;
                    self.looking.end(RemoteEnd::Fault, now());
                }
            }
        }
    }

    fn look_at_line(&mut self) {
        for _ in 0..ROUND {
            let Some(line) = self.line.as_mut().filter(|_| self.looking.can_hear()) else {
                break;
            };
            match line.receive() {
                Ok(Some((PassedEvent::Data(bytes), _))) => self.looking.arrived(&bytes, now()),
                Ok(None) => break,
                Err(_) => self.lose_line(),
            }
        }
    }

    fn lose_line(&mut self) {
        self.line = None;
        self.looking.line_is_gone(now());
    }

    /// To the other computer and to `devices`.
    fn send(&mut self) {
        if self.send_to_line().is_err() {
            // The last thing that the other computer said can still be in the channel.
            self.look_at_line();
            self.lose_line();
        }
        loop {
            let is_behind = self.line.as_ref().is_some_and(Link::is_behind);
            let Some(event) = self.looking.next_event(is_behind, now()) else {
                break;
            };
            if let SessionEvent::Ended(end) = &event {
                log!("over: {}", end.word());
            }
            if let Some(devices) = &mut self.devices {
                let _ = devices.send(&event);
            }
        }
        let is_told = match &mut self.devices {
            Some(devices) => devices.flush().is_err() || !devices.is_behind(),
            None => true,
        };
        // The last picture stays until the chat closes the view.
        if self.looking.is_over() && is_told {
            (self.line, self.devices) = (None, None);
        }
    }

    fn send_to_line(&mut self) -> Result<(), Error> {
        let Some(line) = &mut self.line else {
            return Ok(());
        };
        line.flush()?;
        while !line.is_behind()
            && let Some(bytes) = self.looking.next_bytes(now())
        {
            for piece in bytes.chunks(MAX_TEXT) {
                line.send(&PassedRequest::Send(piece.into()))?;
            }
        }
        Ok(())
    }

    fn rest(&self) -> Result<(), Error> {
        let line = self.line.as_ref();
        let is_behind = self.program.is_behind()
            || line.is_some_and(Link::is_behind)
            || self.devices.as_ref().is_some_and(Link::is_behind);
        let limit = if is_behind {
            Some(RETRY)
        } else {
            self.looking.rest(now())
        };
        let mut handles = vec![self.program.handle()];
        handles.extend(self.devices.as_ref().map(Link::handle));
        // What it says before a session waits in the channel, and must not wake this up.
        let line = line.filter(|_| self.looking.can_hear());
        handles.extend(line.map(Link::handle));
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Nobody looks any more. The other computer should hear of it.
    fn leave(&mut self) {
        self.looking.end(RemoteEnd::Closed, now());
        while !self.looking.is_over() {
            self.send();
            sleep(RETRY);
        }
    }
}

fn main() {
    let mut cell = connect();
    while cell.round().is_ok() {}
    cell.leave();
}
