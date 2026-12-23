//! EvolOS addition: the pool with sleeping threads.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use nr_tensor::parallel::{Sleep, POOL};

static LOCK: Mutex<()> = Mutex::new(());
static WAKEUP: Condvar = Condvar::new();
static SLEPT: AtomicU32 = AtomicU32::new(0);

static SLEEP: Sleep = Sleep {
    wait: |value, expected| {
        let guard = LOCK.lock().unwrap();
        if value.load(SeqCst) == expected {
            SLEPT.fetch_add(1, SeqCst);
            drop(WAKEUP.wait(guard).unwrap());
        }
    },
    wake: |_| {
        let _guard = LOCK.lock().unwrap();
        WAKEUP.notify_all();
    },
};

#[test]
fn every_row_runs_once_even_when_threads_sleep() {
    POOL.set_sleep(&SLEEP);
    for _ in 0..3 {
        std::thread::spawn(|| POOL.worker_loop());
    }
    while POOL.ready_workers() < 3 {
        std::thread::yield_now();
    }
    POOL.activate(3);
    for round in 0..20_000 {
        let sum = AtomicU64::new(0);
        POOL.run(1000, &|start, end| {
            sum.fetch_add((start as u64..end as u64).sum(), SeqCst);
            if round % 500 == 0 && start == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        assert_eq!(sum.load(SeqCst), 499_500);
        if round % 500 == 1 {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    assert!(SLEPT.load(SeqCst) > 0);
}
