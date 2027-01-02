//! As much of the kernel as cells need, in memory: channels, memory of their own and a
//! clock. Cells run one after the other, and time passes only when the test says so.
//! `tests/arriving` uses it too, for several cells at once.

use std::{
    cell::{Cell as Flag, RefCell},
    collections::{BTreeMap, VecDeque},
    panic::resume_unwind,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

use crate::{MANAGER, api};

type Message = (Vec<u8>, Option<Handle>);

/// Where the real kernel lets memory begin.
const PAGE: usize = 4096;

#[derive(Default)]
pub struct Kernel {
    pub now: Duration,
    pub log: Vec<String>,
    /// Every message that went into a channel, with the end of its sender.
    pub sent: Vec<(u32, Vec<u8>)>,
    count: u32,
    /// What waits for the owner of this end of a channel.
    queues: BTreeMap<u32, VecDeque<Message>>,
    /// Of all cells, which cannot give any back. It goes with the last one that has this
    /// kernel, and each cell has it until its thread has ended.
    memory: Vec<Vec<u8>>,
}

/// What a cell says when it has nothing to do.
struct Nap {
    /// When it wants to go on by itself.
    until: Option<Duration>,
    /// It did something since it was woken up.
    was_busy: bool,
}

/// The cell of this thread.
struct Turns {
    /// Its end of the channel to the manager of the cells.
    manager: RefCell<Option<Handle>>,
    sleeps: mpsc::Sender<Nap>,
    wakes: mpsc::Receiver<()>,
    is_busy: Flag<bool>,
}

thread_local! {
    static KERNEL: RefCell<Arc<Mutex<Kernel>>> = RefCell::default();
    static TURNS: RefCell<Option<Turns>> = RefCell::default();
}

/// A new one for this test.
pub fn boot() {
    KERNEL.set(Arc::default());
}

pub fn kernel<T>(step: impl FnOnce(&mut Kernel) -> T) -> T {
    let kernel = KERNEL.with_borrow(Arc::clone);
    step(&mut kernel.lock().unwrap())
}

#[derive(Debug, PartialEq, Eq)]
enum Object {
    /// The numbers of both ends of a channel differ only in the last bit.
    Channel(u32),
    /// Where it is. It stays as long as the kernel.
    Memory(usize),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Handle(Object);

impl Handle {
    pub fn given(number: u32) -> Handle {
        assert_eq!(number, MANAGER);
        let given = TURNS.with_borrow(|turns| turns.as_ref()?.manager.take());
        given.expect("each cell gets it once")
    }

    pub fn channel() -> (Handle, Handle) {
        kernel(|kernel| {
            let first = kernel.count * 2;
            kernel.count += 1;
            for end in [first, first + 1] {
                kernel.queues.insert(end, VecDeque::new());
            }
            let [here, there] = [first, first + 1].map(|end| Handle(Object::Channel(end)));
            (here, there)
        })
    }

    pub fn memory(bytes: u64) -> Result<Handle, api::Error> {
        assert_ne!(bytes, 0);
        // One page more, and no layout with the alignment of a page: for that one, Rust
        // writes the zeros itself on Linux. Then all of it is really used, 64 MB for each
        // start of the cell `keys`, and the tests need more than the computer has.
        let mut room = vec![0; bytes as usize + PAGE];
        let start = room.as_mut_ptr();
        let start = start.wrapping_add(start.align_offset(PAGE));
        kernel(|kernel| kernel.memory.push(room));
        Ok(Handle(Object::Memory(start.expose_provenance())))
    }

    pub fn map(&self, _: bool) -> Result<*mut u8, api::Error> {
        match self.0 {
            Object::Memory(start) => Ok(std::ptr::with_exposed_provenance_mut(start)),
            Object::Channel(_) => Err(api::Error::BadHandle),
        }
    }

    /// Its number. The one of the other end differs only in the last bit.
    pub fn end(&self) -> u32 {
        match self.0 {
            Object::Channel(end) => end,
            Object::Memory(_) => unreachable!("this is a channel"),
        }
    }

    fn is_ready(&self) -> bool {
        kernel(|kernel| {
            let is_open = kernel.queues.contains_key(&(self.end() ^ 1));
            !kernel.queues[&self.end()].is_empty() || !is_open
        })
    }

    pub fn offer(
        &self,
        message: &[u8],
        moved: &mut Option<(Handle, api::Rights)>,
    ) -> Result<(), api::Error> {
        assert!(message.len() <= api::MAX_MESSAGE);
        kernel(|kernel| {
            let queue = kernel.queues.get_mut(&(self.end() ^ 1));
            let queue = queue.ok_or(api::Error::Closed)?;
            if queue.len() >= api::MAX_QUEUE {
                return Err(api::Error::Full);
            }
            let handle = moved.take().map(|(handle, _)| handle);
            queue.push_back((message.into(), handle));
            kernel.sent.push((self.end(), message.into()));
            Ok(())
        })
    }

    pub fn receive(&self) -> Result<Option<Message>, api::Error> {
        kernel(|kernel| {
            let next = kernel.queues.get_mut(&self.end()).unwrap().pop_front();
            if next.is_none() && !kernel.queues.contains_key(&(self.end() ^ 1)) {
                return Err(api::Error::Closed);
            }
            Ok(next)
        })
    }

    /// # Safety
    /// None is needed, it only looks like the real one.
    pub unsafe fn map_constant(&self) -> Result<&'static [u8], api::Error> {
        unreachable!("no test gives a cell a file")
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let Object::Channel(end) = self.0 else {
            return;
        };
        // The handles in the messages close too, but not inside of the lock.
        let kernel = KERNEL.try_with(|kernel| kernel.borrow().clone());
        let queue = kernel.map(|kernel| kernel.lock().unwrap().queues.remove(&end));
        drop(queue);
    }
}

pub fn now() -> Duration {
    kernel(|kernel| kernel.now)
}

pub fn log_line(line: String) {
    kernel(|kernel| kernel.log.push(line));
}

pub fn wait(handles: &[&Handle], limit: Option<Duration>) -> Result<usize, api::Error> {
    assert!(handles.len() <= api::MAX_WAIT);
    let end = limit.map(|limit| now() + limit);
    TURNS.with_borrow(|turns| {
        let turns = turns.as_ref().expect("only a cell waits");
        loop {
            if let Some(at) = handles.iter().position(|handle| handle.is_ready()) {
                turns.is_busy.set(true);
                return Ok(at);
            }
            if end.is_some_and(|end| now() >= end) {
                turns.is_busy.set(true);
                return Err(api::Error::TimedOut);
            }
            let nap = Nap {
                until: end,
                was_busy: turns.is_busy.take(),
            };
            if turns.sleeps.send(nap).is_err() || turns.wakes.recv().is_err() {
                // The test has ended.
                resume_unwind(Box::new(()));
            }
        }
    })
}

/// A cell that runs. It ends when this goes out of scope.
pub struct Cell {
    thread: Option<JoinHandle<()>>,
    sleeps: mpsc::Receiver<Nap>,
    wakes: Option<mpsc::Sender<()>>,
    /// Until when it sleeps now.
    pub until: Option<Duration>,
}

impl Cell {
    /// Runs it until it sleeps. Returns the other end of its channel to the manager too.
    pub fn start(program: fn()) -> (Cell, Handle) {
        let (there, here) = Handle::channel();
        let (sleeps, sleeps_here) = mpsc::channel();
        let (wakes_here, wakes) = mpsc::channel();
        let shared = KERNEL.with_borrow(Arc::clone);
        let thread = thread::spawn(move || {
            KERNEL.set(shared);
            TURNS.set(Some(Turns {
                manager: RefCell::new(Some(there)),
                sleeps,
                wakes,
                is_busy: Flag::new(true),
            }));
            program();
        });
        let mut cell = Cell {
            thread: Some(thread),
            sleeps: sleeps_here,
            wakes: Some(wakes_here),
            until: None,
        };
        cell.sleeps();
        (cell, here)
    }

    /// Until it sleeps. Returns whether it did anything.
    fn sleeps(&mut self) -> bool {
        match self.sleeps.recv_timeout(Duration::from_secs(20)) {
            Ok(nap) => {
                self.until = nap.until;
                nap.was_busy
            }
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("the cell never sleeps"),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let ended = self.thread.take().unwrap().join();
                resume_unwind(ended.unwrap_err());
            }
        }
    }

    /// Lets it do what there is to do. Returns whether there was anything.
    pub fn turn(&mut self) -> bool {
        let wakes = self.wakes.as_ref().unwrap();
        // If it has ended, `sleeps` says why.
        let _ = wakes.send(());
        self.sleeps()
    }
}

impl Drop for Cell {
    fn drop(&mut self) {
        self.wakes = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
