//! Sends a copy of this screen to a manager of the unit, as long as one looks. It has
//! no rights: the display gives it a copy that it can only read, and the network one
//! connection. The cell `devices` decided that it may start.
#![no_std]
#![no_main]

use core::time::Duration;

use evolos_cell::{Handle, Registers, api::Error, log, now, sleep, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, MAX_TEXT, PassedEvent, PassedRequest, ROUND, RemoteEnd, RemoteSide,
    Service, SessionEvent, SessionRequest, ShowEvent, ShowRequest, ToManager, VERSION,
};
use evolos_random::{fill, use_seed};
use evolos_remote::{Next, Showing};

type Devices = Link<SessionEvent, SessionRequest>;
type Line = Link<PassedRequest, PassedEvent>;
type Display = Link<ShowRequest, ShowEvent>;

evolos_cell::main!(main, heap: 8 << 20);

/// While the other side does not read.
const RETRY: Duration = Duration::from_millis(1);
/// Tiles between two looks at the channels, so a stop never has to wait.
const TILES: usize = 4;

struct Cell {
    showing: Showing,
    devices: Devices,
    line: Line,
    display: Display,
    /// `None` until the display has made it.
    copy: Option<Registers<'static>>,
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
                    Service::Show | Service::Operate => display = Some(channel),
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
        showing: Showing::new(fill),
        devices: Link::new(devices.expect("it is there")),
        line: Link::new(line.expect("it is there")),
        display: Link::new(display.expect("it is there")),
        copy: None,
    }
}

/// The display ended the copy, for example because a person here stopped the session. From
/// now on, nobody hears anything from this cell. The manager ends it in a moment, and
/// only it knows why.
fn wait_for_the_end() -> ! {
    loop {
        sleep(Duration::from_secs(60));
    }
}

/// Reads points of the copy, from the one with this number on.
fn points_of(copy: Option<Registers<'static>>) -> impl FnMut(usize, &mut [u32]) {
    move |start, line| {
        let Some(copy) = &copy else { return };
        for (index, point) in line.iter_mut().enumerate() {
            *point = copy.read(4 * (start + index));
        }
    }
}

impl Cell {
    /// Fails only if `devices` is gone.
    fn round(&mut self) -> Result<(), Error> {
        self.look_at_display();
        for _ in 0..ROUND {
            let Some((request, _)) = self.devices.receive()? else {
                break;
            };
            if let SessionRequest::Start(start) = &request {
                use_seed(Some(start.seed.clone()));
            }
            self.showing.request(request, now());
        }
        self.look_at_line();
        self.pass_on();
        let has_more = self.send();
        while let Some(event) = self.showing.next_event(self.line.is_behind(), now()) {
            self.devices.send(&event)?;
        }
        if self.showing.is_over() {
            return self.devices.flush();
        }
        let is_behind =
            self.line.is_behind() || self.devices.is_behind() || self.display.is_behind();
        let limit = if has_more {
            Some(Duration::ZERO)
        } else if is_behind {
            Some(RETRY)
        } else {
            self.showing.rest(now())
        };
        let handles = [
            self.devices.handle(),
            self.display.handle(),
            self.line.handle(),
        ];
        // What waits in the channel must not wake this up.
        let count = if self.can_read_line() { 3 } else { 2 };
        match wait(&handles[..count], limit) {
            Ok(_) | Err(Error::TimedOut) => self.devices.flush(),
            Err(error) => Err(error),
        }
    }

    fn look_at_display(&mut self) {
        for _ in 0..ROUND {
            let (event, memory) = match self.display.receive() {
                Ok(Some(message)) => message,
                Ok(None) => break,
                Err(_) => wait_for_the_end(),
            };
            if let ShowEvent::Screen { width, height } = event {
                let copy = memory.and_then(|memory| Registers::map_to_read(&memory).ok());
                let bytes = 4 * u64::from(width) * u64::from(height);
                self.copy = copy.filter(|copy| copy.bytes() as u64 >= bytes);
                if self.copy.is_none() {
                    log!("the copy of the screen is missing or too small");
                    let end = SessionRequest::End(RemoteEnd::Fault);
                    return self.showing.request(end, now());
                }
            }
            self.showing.show(event, now());
        }
    }

    /// Not before a session. And while the display does not read, what the person far away
    /// does waits in the network and does not pile up here.
    fn can_read_line(&self) -> bool {
        self.showing.can_hear() && !self.display.is_behind()
    }

    fn look_at_line(&mut self) {
        if self.can_read_line() {
            self.read_line();
        }
    }

    fn read_line(&mut self) {
        for _ in 0..ROUND {
            if !self.showing.can_hear() {
                break;
            }
            match self.line.receive() {
                Ok(Some((PassedEvent::Data(bytes), _))) => self.showing.arrived(&bytes, now()),
                Ok(None) => break,
                Err(_) => return self.showing.line_is_gone(now()),
            }
        }
    }

    /// What the person far away does, as long as the display reads. The rest waits in
    /// [`Showing`].
    fn pass_on(&mut self) {
        let mut sent = self.display.flush();
        while sent.is_ok()
            && !self.display.is_behind()
            && let Some(request) = self.showing.next_request(now(), points_of(self.copy))
        {
            sent = self.display.send(&request);
        }
        if sent.is_err() {
            wait_for_the_end();
        }
    }

    /// The last thing that the other computer said can still be in the channel.
    fn lose_line(&mut self) {
        self.read_line();
        self.showing.line_is_gone(now());
    }

    /// Returns whether there may be more to do at once.
    fn send(&mut self) -> bool {
        if self.line.flush().is_err() {
            self.lose_line();
            return false;
        }
        for _ in 0..TILES {
            if self.line.is_behind() {
                return false;
            }
            match self.showing.next(now(), points_of(self.copy)) {
                Next::Bytes(bytes) => {
                    let mut pieces = bytes.chunks(MAX_TEXT);
                    let send = |piece: &[u8]| self.line.send(&PassedRequest::Send(piece.into()));
                    if pieces.try_for_each(send).is_err() {
                        self.lose_line();
                        return false;
                    }
                }
                Next::Again => {}
                Next::Nothing => return false,
            }
        }
        true
    }
}

fn main() {
    let mut cell = connect();
    while !cell.showing.is_over() {
        if let Err(error) = cell.round() {
            log!("device management is gone: {error:?}");
            break;
        }
    }
    let (pictures, bytes) = cell.showing.sent();
    log!("sent {pictures} pictures, {} KB", bytes / 1000);
}
