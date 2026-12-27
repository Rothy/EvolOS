//! Runs once, after a person agreed. It can reach the disk that EvolOS started
//! from, only for reading, and the one disk that the manager opened.
#![no_std]
#![no_main]

extern crate alloc;

mod disk;

use core::time::Duration;
use evolos_cell::{Handle, log, now, random, sleep, wait};
use evolos_install::{Random, install};
use evolos_protocol::{
    FromManager, InstallEvent, InstallProblem, Link, MANAGER, SavedFiles, Service, ToManager,
    VERSION,
};

use disk::Lent;

evolos_cell::main!(main, heap: 20 << 20);

/// The manager connects everything at once.
const PATIENCE: Duration = Duration::from_secs(30);
/// For the last message.
const FAREWELL: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_millis(1);

struct Around {
    manager: Link<ToManager, FromManager>,
    /// The chat, which can start again meanwhile.
    person: Option<Link<InstallEvent, ()>>,
    last: InstallEvent,
    /// Where the volume begins that EvolOS started from.
    files: Option<SavedFiles>,
    from: Option<Handle>,
    to: Option<Handle>,
}

fn main() {
    let mut around = Around {
        manager: Link::new(Handle::given(MANAGER)),
        person: None,
        last: InstallEvent::Progress { percent: 0 },
        files: None,
        from: None,
        to: None,
    };
    let result = run(&mut around);
    log!("installation: {result:?}");
    around.tell(match result {
        Ok(()) => InstallEvent::Done,
        Err(problem) => InstallEvent::Failed(problem),
    });
    let deadline = now() + FAREWELL;
    while around.is_behind() && now() < deadline {
        sleep(RETRY);
    }
}

fn run(around: &mut Around) -> Result<(), InstallProblem> {
    let deadline = now() + PATIENCE;
    while around.to.is_none() {
        let left = deadline.checked_sub(now()).ok_or(InstallProblem::Disk)?;
        let _ = wait(&[around.manager.handle()], Some(left));
        around.listen();
    }
    let to = around.to.take().ok_or(InstallProblem::Disk)?;
    let files = around.files.take().ok_or(InstallProblem::Source)?;
    let from = around.from.take().ok_or(InstallProblem::Source)?;
    let mut from = Lent::open(Link::new(from)).ok_or(InstallProblem::Source)?;
    let mut to = Lent::open(Link::new(to)).ok_or(InstallProblem::Disk)?;
    let numbers = Random {
        id: sixteen(),
        disk: sixteen(),
        partition: sixteen(),
        serial: (random() as u32).to_le_bytes(),
    };
    let blocks = to.blocks;
    let tell = |percent| around.tell(InstallEvent::Progress { percent });
    install(&mut from, files.start, &mut to, blocks, numbers, tell)
}

fn sixteen() -> [u8; 16] {
    let number = u128::from(random()) << 64 | u128::from(random());
    number.to_le_bytes()
}

impl Around {
    fn listen(&mut self) {
        while let Some((message, handle)) = self.manager.receive().expect("the manager is gone") {
            match (message, handle) {
                (FromManager::SavedFiles(files), _) => self.files = files,
                (
                    FromManager::Connect {
                        service,
                        version: VERSION,
                    },
                    Some(channel),
                ) => match service {
                    Service::Install => {
                        self.person = Some(Link::new(channel));
                        self.send();
                    }
                    Service::StartDisk => self.from = Some(channel),
                    Service::Blocks => self.to = Some(channel),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn tell(&mut self, event: InstallEvent) {
        self.last = event;
        self.send();
        self.listen();
    }

    /// Nobody has to listen.
    fn send(&mut self) {
        let last = self.last;
        self.person
            .take_if(|person| person.send(&last).is_err() || person.flush().is_err());
    }

    fn is_behind(&mut self) -> bool {
        self.person.take_if(|person| person.flush().is_err());
        self.person.as_ref().is_some_and(Link::is_behind)
    }
}
