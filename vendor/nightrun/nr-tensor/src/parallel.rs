//! Spin-worker pool for splitting matvec rows across cores.
//!
//! Workers (UEFI application processors on bare metal, std threads on the
//! host) call `POOL.worker_loop()` once and never return; the main core
//! posts jobs and participates in the work. Workers use only atomics and
//! compute — no firmware/OS calls — so the same code runs everywhere.
//!
//! EvolOS change: with `set_sleep` both sides spin only for a moment and then
//! sleep, so an idle model costs no processor time.

use core::sync::atomic::{AtomicPtr, AtomicU32, AtomicUsize, Ordering::SeqCst};

/// How to wait for a number to change without using the processor.
pub struct Sleep {
    /// Returns when woken, when `value` is not `expected`, or for no reason.
    pub wait: fn(value: &AtomicU32, expected: u32),
    /// Wakes everyone who waits for `value`.
    pub wake: fn(value: &AtomicU32),
}

/// Roughly 50 microseconds, longer than the usual gap between two jobs.
const SPINS: u32 = 1000;

struct Task<'a> {
    run: &'a (dyn Fn(usize, usize) + Sync),
}

pub struct Pool {
    seq: AtomicU32,
    cursor: AtomicUsize,
    total: AtomicUsize,
    chunk: AtomicUsize,
    done: AtomicU32,
    task: AtomicUsize,
    workers: AtomicUsize,
    ready: AtomicUsize,
    sleep: AtomicPtr<Sleep>,
    sleeping: AtomicU32,
    caller_sleeps: AtomicU32,
}

pub static POOL: Pool = Pool::new();

impl Pool {
    const fn new() -> Pool {
        Pool {
            seq: AtomicU32::new(0),
            cursor: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
            chunk: AtomicUsize::new(1),
            done: AtomicU32::new(0),
            task: AtomicUsize::new(0),
            workers: AtomicUsize::new(0),
            ready: AtomicUsize::new(0),
            sleep: AtomicPtr::new(core::ptr::null_mut()),
            sleeping: AtomicU32::new(0),
            caller_sleeps: AtomicU32::new(0),
        }
    }

    /// Without this call both sides spin until there is something to do.
    pub fn set_sleep(&self, sleep: &'static Sleep) {
        self.sleep
            .store(core::ptr::from_ref(sleep).cast_mut(), SeqCst);
    }

    fn sleep(&self) -> Option<&'static Sleep> {
        // SAFETY: Null or from the `&'static` in `set_sleep`.
        unsafe { self.sleep.load(SeqCst).as_ref() }
    }

    /// Returns when `value` is no longer `old`. `sleepers` tells the other
    /// side that a wakeup is needed. It is raised before the last look at
    /// `value`, and the other side reads it after changing `value`, so one of
    /// the two always notices.
    fn wait_change(&self, value: &AtomicU32, old: u32, sleepers: &AtomicU32) {
        let mut spins = 0;
        while value.load(SeqCst) == old {
            match self.sleep() {
                Some(sleep) if spins >= SPINS => {
                    sleepers.fetch_add(1, SeqCst);
                    (sleep.wait)(value, old);
                    sleepers.fetch_sub(1, SeqCst);
                }
                _ => {
                    spins += 1;
                    core::hint::spin_loop();
                }
            }
        }
    }

    fn wake(&self, value: &AtomicU32, sleepers: &AtomicU32) {
        if sleepers.load(SeqCst) != 0 {
            if let Some(sleep) = self.sleep() {
                (sleep.wake)(value);
            }
        }
    }

    /// How many workers have entered their loop.
    pub fn ready_workers(&self) -> usize {
        self.ready.load(SeqCst)
    }

    /// Activate the pool once `n` workers are spinning.
    pub fn activate(&self, n: usize) {
        assert!(self.ready.load(SeqCst) >= n, "workers not ready");
        self.workers.store(n, SeqCst);
    }

    pub fn active_workers(&self) -> usize {
        self.workers.load(SeqCst)
    }

    /// Entry point for worker threads/APs. Never returns.
    pub fn worker_loop(&self) -> ! {
        let mut last = self.seq.load(SeqCst);
        self.ready.fetch_add(1, SeqCst);
        loop {
            self.wait_change(&self.seq, last, &self.sleeping);
            last = self.seq.load(SeqCst);
            // SAFETY: `run` keeps the Task alive until every worker
            // has bumped `done` for this seq.
            let task = unsafe { &*(self.task.load(SeqCst) as *const Task) };
            self.drain(task);
            self.done.fetch_add(1, SeqCst);
            self.wake(&self.done, &self.caller_sleeps);
        }
    }

    fn drain(&self, task: &Task) {
        let total = self.total.load(SeqCst);
        let chunk = self.chunk.load(SeqCst).max(1);
        loop {
            let start = self.cursor.fetch_add(chunk, SeqCst);
            if start >= total {
                break;
            }
            (task.run)(start, (start + chunk).min(total));
        }
    }

    /// Split `0..total` across the pool; `run(start, end)` must be safe to
    /// call concurrently on disjoint ranges. Runs inline when no workers.
    pub fn run(&self, total: usize, run: &(dyn Fn(usize, usize) + Sync)) {
        let n = self.workers.load(SeqCst);
        if n == 0 || total < 128 {
            run(0, total);
            return;
        }
        let task = Task { run };
        self.total.store(total, SeqCst);
        self.cursor.store(0, SeqCst);
        self.chunk.store((total / ((n + 1) * 4)).max(16), SeqCst);
        self.done.store(0, SeqCst);
        self.task.store(&task as *const Task as usize, SeqCst);
        self.seq.fetch_add(1, SeqCst);
        self.wake(&self.seq, &self.sleeping);
        self.drain(&task);
        loop {
            let done = self.done.load(SeqCst);
            if done as usize >= n {
                break;
            }
            self.wait_change(&self.done, done, &self.caller_sleeps);
        }
    }
}
