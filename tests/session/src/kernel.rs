//! As much of the kernel as these cells need: channels, memory, rights, and the end of a
//! cell. The time is the real one.

use std::{
    boxed::Box,
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    marker::PhantomData,
    panic::resume_unwind,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::{
    MANAGER, Seed,
    api::{Error, MAX_MESSAGE, MAX_QUEUE, MAX_WAIT, Rights},
};

type Message = (Vec<u8>, Option<Handle>);

struct State {
    began: Instant,
    log: Vec<String>,
    count: u32,
    /// What waits for the owner of this end.
    queues: BTreeMap<u32, VecDeque<Message>>,
    has_memory: bool,
}

struct Kernel {
    state: Mutex<State>,
    news: Condvar,
}

/// The cell of this thread. Each one has its own random numbers: the real ones have a
/// lock for one cell, and only the kernel of EvolOS can wait for it.
#[derive(Clone, Default)]
struct Me {
    kernel: Option<Arc<Kernel>>,
    /// Its channel to the manager of the cells.
    manager: Arc<Mutex<Option<Handle>>>,
    is_ended: Arc<Mutex<bool>>,
    has_seed: bool,
}

thread_local! {
    static ME: RefCell<Me> = RefCell::default();
}

fn kernel() -> Arc<Kernel> {
    ME.with_borrow(|me| me.kernel.clone().expect("a kernel"))
}

/// A new one for this test.
pub fn boot() {
    let state = Mutex::new(State {
        began: Instant::now(),
        log: Vec::new(),
        count: 0,
        queues: BTreeMap::new(),
        has_memory: true,
    });
    let news = Condvar::new();
    ME.with_borrow_mut(|me| me.kernel = Some(Arc::new(Kernel { state, news })));
}

fn with<T>(step: impl FnOnce(&mut State) -> T) -> T {
    let kernel = kernel();
    let mut state = kernel.state.lock().unwrap();
    let result = step(&mut state);
    kernel.news.notify_all();
    result
}

/// How a cell ends that does not do so by itself.
struct Ended;

/// A cell that has to end does nothing more.
fn check() {
    let is_ended = ME.with_borrow(|me| *me.is_ended.lock().unwrap());
    if is_ended {
        resume_unwind(Box::new(Ended));
    }
}

pub fn log() -> Vec<String> {
    with(|state| state.log.clone())
}

pub fn use_up_memory() {
    with(|state| state.has_memory = false);
}

#[derive(Debug, PartialEq, Eq)]
enum Object {
    /// The numbers of both ends of a channel differ only in the last bit.
    Channel(u32),
    /// Where it is, and how many bytes. It stays until the end of all tests.
    Memory(usize, usize),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Handle {
    object: Object,
    rights: Rights,
}

impl Handle {
    pub fn given(number: u32) -> Handle {
        assert_eq!(number, MANAGER);
        let given = ME.with_borrow(|me| me.manager.lock().unwrap().take());
        given.expect("each number is given once")
    }

    pub fn channel() -> Result<(Handle, Handle), Error> {
        Ok(with(|state| {
            let first = state.count * 2;
            state.count += 1;
            let end = |end| {
                state.queues.insert(end, VecDeque::new());
                Handle {
                    object: Object::Channel(end),
                    rights: Rights::ALL,
                }
            };
            let [here, there] = [first, first + 1].map(end);
            (here, there)
        }))
    }

    pub fn memory(bytes: u64) -> Result<Handle, Error> {
        if !with(|state| state.has_memory) {
            return Err(Error::NoMemory);
        }
        let bytes = usize::try_from(bytes).unwrap();
        // Points have to lie at multiples of four.
        let words = vec![0_u32; bytes.div_ceil(4)].into_boxed_slice();
        let start = Box::leak(words).as_mut_ptr().expose_provenance();
        Ok(Handle {
            object: Object::Memory(start, bytes),
            rights: Rights::ALL,
        })
    }

    pub fn duplicate(&self, rights: Rights) -> Result<Handle, Error> {
        let Object::Memory(start, bytes) = self.object else {
            unreachable!("nobody shares a channel");
        };
        if !self.rights.contains(Rights::TRANSFER) {
            return Err(Error::Denied);
        }
        Ok(Handle {
            object: Object::Memory(start, bytes),
            rights: self.rights.intersection(rights),
        })
    }

    pub fn size(&self) -> Result<u64, Error> {
        match self.object {
            Object::Memory(_, bytes) => Ok(bytes as u64),
            Object::Channel(_) => Err(Error::BadHandle),
        }
    }

    pub fn map(&self, writable: bool) -> Result<*mut u8, Error> {
        let write = if writable {
            Rights::WRITE
        } else {
            Rights::NONE
        };
        match self.object {
            _ if !self.rights.contains(Rights::READ.union(write)) => Err(Error::Denied),
            Object::Memory(start, _) => Ok(std::ptr::with_exposed_provenance_mut(start)),
            Object::Channel(_) => Err(Error::BadHandle),
        }
    }

    fn end(&self) -> u32 {
        match self.object {
            Object::Channel(end) => end,
            Object::Memory(..) => unreachable!("this is a channel"),
        }
    }

    pub fn offer(&self, message: &[u8], moved: &mut Option<(Handle, Rights)>) -> Result<(), Error> {
        check();
        assert!(message.len() <= MAX_MESSAGE);
        assert!(self.rights.contains(Rights::WRITE));
        with(|state| {
            let queue = state.queues.get_mut(&(self.end() ^ 1));
            let queue = queue.ok_or(Error::Closed)?;
            if queue.len() >= MAX_QUEUE {
                return Err(Error::Full);
            }
            let handle = moved.take().map(|(mut handle, rights)| {
                assert!(handle.rights.contains(Rights::TRANSFER));
                handle.rights = handle.rights.intersection(rights);
                handle
            });
            queue.push_back((message.into(), handle));
            Ok(())
        })
    }

    pub fn receive(&self) -> Result<Option<Message>, Error> {
        check();
        assert!(self.rights.contains(Rights::READ));
        with(|state| {
            let next = state.queues.get_mut(&self.end()).unwrap().pop_front();
            if next.is_none() && !state.queues.contains_key(&(self.end() ^ 1)) {
                return Err(Error::Closed);
            }
            Ok(next)
        })
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let Object::Channel(end) = self.object else {
            return;
        };
        // The handles in the messages close too, but not inside of the lock.
        let me = ME.try_with(|me| me.borrow().kernel.clone());
        if let Ok(Some(kernel)) = me {
            let queue = kernel.state.lock().unwrap().queues.remove(&end);
            kernel.news.notify_all();
            drop(queue);
        }
    }
}

/// Memory of another cell. Reading is all that it can do.
#[derive(Clone, Copy)]
pub struct Registers<'a> {
    start: *const u8,
    bytes: usize,
    memory: PhantomData<&'a ()>,
}

impl Registers<'_> {
    pub fn map_to_read(memory: &Handle) -> Result<Registers<'static>, Error> {
        Ok(Registers {
            start: memory.map(false)?,
            bytes: memory.size()? as usize,
            memory: PhantomData,
        })
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn read(&self, offset: usize) -> u32 {
        assert!(offset + 4 <= self.bytes && offset.is_multiple_of(4));
        // SAFETY: Checked to be inside, and it stays. Every access really happens.
        unsafe { self.start.add(offset).cast::<u32>().read_volatile() }
    }
}

pub fn use_seed(seed: Option<Seed>) {
    ME.with_borrow_mut(|me| me.has_seed = seed.is_some());
}

pub fn fill(bytes: &mut [u8]) -> bool {
    ME.with_borrow(|me| me.has_seed) && getrandom::fill(bytes).is_ok()
}

pub fn now() -> Duration {
    check();
    with(|state| state.began.elapsed())
}

pub fn log_line(line: String) {
    with(|state| state.log.push(line));
}

pub fn sleep(time: Duration) {
    let _ = wait(&[], Some(time));
}

pub fn wait(handles: &[&Handle], limit: Option<Duration>) -> Result<usize, Error> {
    assert!(handles.len() <= MAX_WAIT);
    let end = limit.map(|limit| Instant::now() + limit);
    let kernel = kernel();
    let mut state = kernel.state.lock().unwrap();
    loop {
        let is_ended = ME.with_borrow(|me| *me.is_ended.lock().unwrap());
        if is_ended {
            drop(state);
            check();
            unreachable!("it has ended");
        }
        let is_ready = |handle: &&Handle| {
            let end = handle.end();
            !state.queues[&end].is_empty() || !state.queues.contains_key(&(end ^ 1))
        };
        if let Some(at) = handles.iter().position(is_ready) {
            return Ok(at);
        }
        let rest = end.map(|end| end.saturating_duration_since(Instant::now()));
        if rest.is_some_and(|rest| rest.is_zero()) {
            return Err(Error::TimedOut);
        }
        let rest = rest.unwrap_or(Duration::from_secs(1));
        state = kernel.news.wait_timeout(state, rest).unwrap().0;
    }
}

/// A cell that runs. It ends when this goes out of scope.
pub struct Cell {
    thread: Option<JoinHandle<()>>,
    is_ended: Arc<Mutex<bool>>,
    kernel: Arc<Kernel>,
}

/// Returns the other end of its channel to the manager too.
pub fn start(program: fn()) -> (Cell, Handle) {
    let (here, there) = Handle::channel().unwrap();
    let me = Me {
        kernel: Some(kernel()),
        manager: Arc::new(Mutex::new(Some(there))),
        is_ended: Arc::default(),
        has_seed: false,
    };
    let (kernel, is_ended) = (kernel(), me.is_ended.clone());
    let thread = thread::spawn(move || {
        ME.set(me);
        program();
    });
    let cell = Cell {
        thread: Some(thread),
        is_ended,
        kernel,
    };
    (cell, here)
}

impl Cell {
    /// Whether it has ended by itself. It may not fall over.
    pub fn has_ended(&mut self) -> bool {
        let is_over = |thread: &mut JoinHandle<()>| thread.is_finished();
        if let Some(thread) = self.thread.take_if(is_over) {
            thread.join().expect("it ends without a fault");
        }
        self.thread.is_none()
    }
}

impl Drop for Cell {
    fn drop(&mut self) {
        {
            // It looks at that only inside of this lock, or before it does anything.
            let _state = self.kernel.state.lock();
            *self.is_ended.lock().unwrap() = true;
        }
        self.kernel.news.notify_all();
        let ended = self.thread.take().map(JoinHandle::join);
        if let Some(Err(fault)) = ended
            && !fault.is::<Ended>()
            && !thread::panicking()
        {
            resume_unwind(fault);
        }
    }
}
